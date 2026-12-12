//! Closed-bar tracking. Each sweep shares grids and series across plans. Only series
//! containing the last confirmed close may survive a sweep.
use crate::{
    plan_schedule::{plan_pending, plan_record_attempt, plan_reference_request},
    scan_io::{Io, ScanRequest},
};
use pyo3::{
    exceptions::PyException,
    prelude::*,
    types::{PyDict, PyList, PySet},
};

type Obj = Py<PyAny>;
type ResultObj = PyResult<Obj>;
type BoundObj<'py> = Bound<'py, PyAny>;

#[pyclass(frozen)]
struct Grid {
    slots: Obj,
    days: Obj,
    market: String,
    cache: Py<PyDict>,
}

#[pymethods]
impl Grid {
    fn __call__<'py>(&self, py: Python<'py>, period: &str) -> PyResult<BoundObj<'py>> {
        let cache = self.cache.bind(py);
        let key = (&self.market, period);
        if let Some(grid) = cache.get_item(key)? {
            return Ok(grid);
        }
        let grid = self.slots.call1(py, (&self.market, period, &self.days))?;
        cache.set_item(key, &grid)?;
        Ok(grid.into_bound(py))
    }
}

enum Source {
    // A caller may provide an independent historical feed to replay one plan.
    External(Obj),
    Sweep { symbol: String, feeds: Py<PyDict> },
}

struct Check {
    host: Obj,
    tracker: Obj,
    market: String,
    plan: Obj,
    today: Obj,
    now: f64,
    days: Obj,
    grid: Obj,
    source: Source,
}

enum Fetch {
    Ready(Obj),
    Pending {
        request: Obj,
        grid: Obj,
        closed: Option<i64>,
    },
}

fn last_confirmed(grid: &BoundObj<'_>, now: f64) -> PyResult<Option<i64>> {
    let (mut lo, mut hi) = (0, grid.len()?);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let end: i64 = grid.get_item(mid)?.get_item(1)?.extract()?;
        if end as f64 <= now - 5.0 {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 {
        Ok(None)
    } else {
        grid.get_item(lo - 1)?.get_item(1)?.extract()
    }
}

impl Check {
    async fn feed(&self, io: &Io, period: &str, mode: &str, retry: bool) -> ResultObj {
        let (symbol, feeds) = match &self.source {
            Source::External(feed) => {
                let request = Python::with_gil(|py| {
                    let kw = PyDict::new(py);
                    kw.set_item("retry", retry)?;
                    feed.call(py, (period, mode), Some(&kw))
                })?;
                return io.wait(request).await;
            }
            Source::Sweep { symbol, feeds } => (symbol, feeds),
        };
        let key = (symbol, period, mode);
        let query = Python::with_gil(|py| -> PyResult<_> {
            let shared = feeds.bind(py);
            if let Some(series) = shared.get_item(key)? {
                return Ok(Fetch::Ready(series.unbind()));
            }
            let grid = self.grid.call1(py, (period,))?;
            let closed = last_confirmed(grid.bind(py), self.now)?;
            let tracker = self.tracker.bind(py);
            let cached = tracker
                .getattr("series_cache")?
                .call_method1("get", (key,))?;
            if !retry && !cached.is_none() && cached.get_item(0)?.eq(closed)? {
                let series = cached.get_item(1)?;
                shared.set_item(key, &series)?;
                return Ok(Fetch::Ready(series.unbind()));
            }
            let args = PyDict::new(py);
            args.set_item("limit", 10000)?;
            args.set_item("refresh", true)?;
            let request = tracker.call_method("load_bars", key, Some(&args))?.unbind();
            Ok(Fetch::Pending {
                request,
                grid,
                closed,
            })
        });
        let received = match query {
            Ok(Fetch::Ready(series)) => return Ok(series),
            Ok(Fetch::Pending {
                request,
                closed,
                grid,
            }) => {
                let result = io.wait(request).await;
                Python::with_gil(|py| -> ResultObj {
                    let payload = result?.into_bound(py);
                    if payload.call_method1("get", ("stale",))?.is_truthy()?
                        || payload.call_method1("get", ("revalidate",))?.is_truthy()?
                    {
                        return Ok(py.None());
                    }
                    let series = self.host.bind(py).call_method1(
                        "Series",
                        (&self.market, period, grid, payload.get_item("bars")?, mode),
                    )?;
                    if series.getattr("by_end")?.contains(closed)? {
                        self.tracker
                            .bind(py)
                            .getattr("series_cache")?
                            .set_item(key, (closed, &series))?;
                    }
                    Ok(series.unbind())
                })
            }
            Err(e) => Err(e),
        };
        Python::with_gil(|py| {
            let series = match received {
                Ok(value) => value,
                Err(e) if e.is_instance_of::<PyException>(py) => py.None(),
                Err(e) => return Err(e),
            };
            feeds.bind(py).set_item(key, &series)?;
            Ok(series)
        })
    }

    async fn run(self, io: &Io) -> PyResult<()> {
        let (pending, upcoming, rows, today) = Python::with_gil(|py| -> PyResult<_> {
            let app = self.host.bind(py);
            let tx = app
                .getattr("ledger")?
                .call_method1("transaction", (self.tracker.getattr(py, "connect")?,))?;
            let delta = app
                .getattr("timedelta")?
                .call1((app.getattr("LOOKBACK")?,))?;
            let cutoff = self.today.bind(py).sub(delta)?.str()?.to_string();
            let (pending, upcoming) = plan_pending(
                &tx,
                self.plan.bind(py),
                &self.market,
                &cutoff,
                self.now,
                self.grid.bind(py),
            )?;
            Ok((
                pending.unbind(),
                upcoming.unbind(),
                PyList::empty(py).unbind(),
                self.today.bind(py).str()?.to_string(),
            ))
        })?;
        for i in 0..Python::with_gil(|py| pending.bind(py).len()) {
            let (job, period, retry, reference) = Python::with_gil(|py| -> PyResult<_> {
                let job = pending.bind(py).get_item(i)?;
                let request = plan_reference_request(&job.get_item(2)?, &self.market, false)?
                    .map(|(p, m)| -> PyResult<(String, String)> {
                        Ok((p.extract()?, m.extract()?))
                    })
                    .transpose()?;
                Ok((
                    job.clone().unbind(),
                    job.get_item(1)?.extract::<String>()?,
                    job.get_item(4)?.is_truthy()?,
                    request,
                ))
            })?;
            let series = self.feed(io, &period, "regular", retry).await?;
            let reference = match reference {
                Some((p, m)) => self.feed(io, &p, &m, retry).await?,
                None => Python::with_gil(|py| py.None()),
            };
            let observation = Python::with_gil(|py| {
                let job = job.bind(py);
                let app = self.host.bind(py);
                app.getattr("asyncio")?
                    .call_method1(
                        "to_thread",
                        (
                            app.getattr("observe")?,
                            &self.market,
                            job.get_item(2)?,
                            job.get_item(0)?,
                            &period,
                            series,
                            reference,
                            job.get_item(3)?,
                        ),
                    )
                    .map(Bound::unbind)
            })?;
            let row = io.wait(observation).await?;
            Python::with_gil(|py| {
                plan_record_attempt(
                    row.bind(py),
                    &job.bind(py).get_item(4)?,
                    upcoming.bind(py),
                    &self.market,
                    &period,
                    &today,
                    self.now,
                    self.days.bind(py).downcast::<PyDict>()?,
                    &self.host.bind(py).getattr("session")?,
                )?;
                rows.bind(py).append(row)
            })?;
        }
        let count = Python::with_gil(|py| rows.bind(py).len());
        if count > 0 {
            let store = Python::with_gil(|py| {
                let app = self.host.bind(py);
                let tracker = self.tracker.bind(py);
                let kwargs = PyDict::new(py);
                let path = tracker.getattr("database_path")?;
                if path.is_truthy()? {
                    kwargs.set_item("database_path", path)?;
                }
                app.getattr("asyncio")?
                    .call_method(
                        "to_thread",
                        (
                            app.getattr("persist")?,
                            tracker.getattr("connect")?,
                            &self.market,
                            &self.plan,
                            &rows,
                            &self.days,
                            self.now,
                        ),
                        Some(&kwargs),
                    )
                    .map(Bound::unbind)
            })?;
            io.wait(store).await?;
        }
        Python::with_gil(|py| -> PyResult<()> {
            let tracker = self.tracker.bind(py);
            let plan = self.plan.bind(py);
            let id = plan.get_item("id")?;
            let mut times = upcoming.bind(py).iter().map(|v| v.extract::<f64>());
            let next = match times.next() {
                None => self.now + 86400.,
                Some(value) => times.try_fold(value?, |t, v| v.map(|s| t.min(s)))?,
            };
            tracker
                .getattr("next_check")?
                .set_item((&id, plan.get_item("revision")?), next)?;
            if count > 0 {
                let days = rows
                    .bind(py)
                    .iter()
                    .map(|v| v.get_item("day")?.extract::<String>())
                    .collect::<PyResult<Vec<_>>>()?;
                self.host.bind(py).call_method1(
                    "report",
                    (
                        tracker.getattr("connect")?,
                        &self.market,
                        id,
                        days.into_iter().max(),
                        py.None(),
                    ),
                )?;
            }
            Ok(())
        })
    }
}

#[pyfunction]
pub fn tracker_check(
    host: Obj,
    tracker: Obj,
    plan: Obj,
    market: String,
    today: Obj,
    now: f64,
    days: Obj,
    grid: Obj,
    feed: Obj,
) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        Check {
            host,
            tracker,
            market,
            plan,
            today,
            now,
            days,
            grid,
            source: Source::External(feed),
        }
        .run(&io)
        .await?;
        Ok(Python::with_gil(|py| py.None()))
    })
}

fn active(plans: &BoundObj<'_>, tracker: &BoundObj<'_>) -> PyResult<Vec<(String, Obj)>> {
    let py = plans.py();
    let symbols = PySet::empty(py)?;
    let versions = PySet::empty(py)?;
    let mut enabled = Vec::new();
    for row in plans.try_iter()? {
        let row = row?;
        let plan = row.get_item(1)?;
        symbols.add(plan.get_item("symbol")?)?;
        versions.add((plan.get_item("id")?, plan.get_item("revision")?))?;
        enabled.push((row.get_item(0)?.extract()?, plan.unbind()));
    }
    for (name, keys) in [("series_cache", symbols), ("next_check", versions)] {
        let cache = tracker.getattr(name)?.downcast_into::<PyDict>()?;
        for key in cache.keys().iter() {
            let keep = if name == "series_cache" {
                keys.contains(key.get_item(0)?)?
            } else {
                keys.contains(&key)?
            };
            if !keep {
                cache.del_item(key)?;
            }
        }
    }
    Ok(enabled)
}

async fn calendar(
    io: &Io,
    host: &Obj,
    tracker: &Obj,
    plans: &[(String, Obj)],
    market: &str,
    today: &Obj,
    symbol: &str,
    now: f64,
) -> PyResult<Option<Obj>> {
    let key = (market, today);
    let (cached, pending) = Python::with_gil(|py| -> PyResult<_> {
        let t = tracker.bind(py);
        if t.getattr("calendar_retry")?
            .call_method1("get", (key, 0))?
            .gt(now)?
        {
            return Ok((None, None));
        }
        let cached = t.getattr("calendars")?.call_method1("get", (key,))?;
        if !cached.is_none() {
            return Ok((Some(cached.unbind()), None));
        }
        let work = host.bind(py).getattr("asyncio")?.call_method1(
            "to_thread",
            (t.getattr("calendar")?.getattr("days")?, symbol),
        )?;
        Ok((None, Some(work.unbind())))
    })?;
    let Some(pending) = pending else {
        return Ok(cached);
    };
    let response = io.wait(pending).await;
    Python::with_gil(|py| {
        let t = tracker.bind(py);
        match response {
            Ok(days) if days.bind(py).is_truthy()? => {
                let calendars = t.getattr("calendars")?.downcast_into::<PyDict>()?;
                for k in calendars.keys().iter() {
                    if k.get_item(0)?.eq(market)? {
                        calendars.del_item(k)?;
                    }
                }
                calendars.set_item(key, &days)?;
                Ok(Some(days))
            }
            Err(e) if !e.is_instance_of::<PyException>(py) => Err(e),
            _ => {
                t.getattr("calendar_retry")?.set_item(key, now + 1800.)?;
                for (m, plan) in plans {
                    if m == market {
                        host.bind(py).call_method1(
                            "report",
                            (
                                t.getattr("connect")?,
                                m,
                                plan.bind(py).get_item("id")?,
                                py.None(),
                                "交易日历不可用，30 分钟后重试",
                            ),
                        )?;
                    }
                }
                Ok(None)
            }
        }
    })
}

#[pyfunction]
pub fn tracker_sweep(host: Obj, tracker: Obj, clock: Obj) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let (now, query, grids, feeds) = Python::with_gil(|py| -> PyResult<_> {
            let app = host.bind(py);
            let work = app.getattr("asyncio")?.call_method1(
                "to_thread",
                (
                    app.getattr("enabled_plans")?,
                    tracker.getattr(py, "connect")?,
                ),
            )?;
            Ok((
                clock.bind(py).call_method0("timestamp")?.extract::<f64>()?,
                work.unbind(),
                PyDict::new(py).unbind(),
                PyDict::new(py).unbind(),
            ))
        })?;
        let enabled = io.wait(query).await?;
        let plans = Python::with_gil(|py| active(enabled.bind(py), tracker.bind(py)))?;
        for (market, plan) in &plans {
            let due = Python::with_gil(|py| -> PyResult<_> {
                let p = plan.bind(py);
                let key = (p.get_item("id")?, p.get_item("revision")?);
                if tracker
                    .bind(py)
                    .getattr("next_check")?
                    .call_method1("get", (key, 0))?
                    .gt(now)?
                {
                    return Ok(None);
                }
                let zone = host.bind(py).getattr("ZONES")?.get_item(market)?;
                let today = clock
                    .bind(py)
                    .call_method1("astimezone", (zone,))?
                    .call_method0("date")?;
                Ok(Some((
                    today.unbind(),
                    p.get_item("symbol")?.extract::<String>()?,
                )))
            })?;
            let Some((today, symbol)) = due else { continue };
            let Some(days) =
                calendar(&io, &host, &tracker, &plans, market, &today, &symbol, now).await?
            else {
                continue;
            };
            let check = Python::with_gil(|py| -> PyResult<_> {
                let grid = Py::new(
                    py,
                    Grid {
                        slots: host.getattr(py, "slots")?,
                        days: days.clone_ref(py),
                        market: market.clone(),
                        cache: grids.clone_ref(py),
                    },
                )?;
                Ok(Check {
                    host: host.clone_ref(py),
                    tracker: tracker.clone_ref(py),
                    market: market.clone(),
                    plan: plan.clone_ref(py),
                    today,
                    now,
                    days,
                    grid: grid.into_any(),
                    source: Source::Sweep {
                        symbol,
                        feeds: feeds.clone_ref(py),
                    },
                })
            })?;
            if let Err(e) = check.run(&io).await {
                Python::with_gil(|py| -> PyResult<()> {
                    if !e.is_instance_of::<PyException>(py) {
                        return Err(e);
                    }
                    let args = PyDict::new(py);
                    args.set_item("exc_info", (e.get_type(py), e.value(py), e.traceback(py)))?;
                    host.bind(py).getattr("LOG")?.call_method(
                        "exception",
                        ("Failed to track plan %s", plan.bind(py).get_item("id")?),
                        Some(&args),
                    )?;
                    Ok(())
                })?;
            }
        }
        Ok(Python::with_gil(|py| py.None()))
    })
}
