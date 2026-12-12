//! Post-close backfill. The trading calendar and history cache live for one sweep only.
use crate::{
    plan_daily_review::{plan_reference_sessions, DailyReview},
    plan_journal::{plan_complete_days, plan_prior_day},
    plan_schedule::plan_reference_request,
    python_db::with_manager,
    scan_io::{Io, ScanRequest},
};
use pyo3::{
    exceptions::{PyException, PyValueError},
    prelude::*,
    types::{PyDict, PyList},
};
use std::collections::HashMap;

type Obj = Py<PyAny>;
type ResultObj = PyResult<Obj>;

struct Backfill {
    host: Obj,
    connect: Obj,
    calendar: Obj,
    load: Obj,
    now: Obj,
    long_only: bool,
    days: HashMap<String, Obj>,
    cache: HashMap<(String, String, String), Obj>,
}

impl Backfill {
    async fn history(&mut self, io: &Io, symbol: &str, period: &str, mode: &str) -> ResultObj {
        let key = (symbol.to_string(), period.to_string(), mode.to_string());
        if let Some(rows) = self.cache.get(&key) {
            return Ok(Python::with_gil(|py| rows.clone_ref(py)));
        }
        let request = Python::with_gil(|py| {
            let args = PyDict::new(py);
            if !matches!(period, "1d" | "1w" | "1mo" | "240m" | "120m" | "60m") {
                args.set_item(
                    "days",
                    self.host.bind(py).getattr("LOOKBACK")?.extract::<i64>()? + 10,
                )?;
            }
            args.set_item("limit", 10000)?;
            args.set_item("refresh", true)?;
            self.load.call(py, (symbol, period, mode), Some(&args))
        })?;
        let response = io.wait(request).await?;
        Python::with_gil(|py| {
            let result = response.bind(py);
            if result.call_method1("get", ("stale",))?.is_truthy()?
                || result.call_method1("get", ("revalidate",))?.is_truthy()?
            {
                return Err(PyValueError::new_err("行情尚未更新，等待重试"));
            }
            let sort = PyDict::new(py);
            sort.set_item(
                "key",
                py.import("operator")?
                    .call_method1("itemgetter", ("time",))?,
            )?;
            let rows = py.import("builtins")?.call_method(
                "sorted",
                (result.get_item("bars")?,),
                Some(&sort),
            )?;
            self.cache.insert(key, rows.clone().unbind());
            Ok(rows.unbind())
        })
    }

    async fn calendar(&mut self, io: &Io, market: &str, symbol: &str) -> ResultObj {
        if let Some(days) = self.days.get(market) {
            return Ok(Python::with_gil(|py| days.clone_ref(py)));
        }
        let request = Python::with_gil(|py| {
            self.host
                .bind(py)
                .getattr("asyncio")?
                .call_method1("to_thread", (self.calendar.getattr(py, "days")?, symbol))
                .map(Bound::unbind)
        })?;
        let days = io.wait(request).await?;
        self.days
            .insert(market.into(), Python::with_gil(|py| days.clone_ref(py)));
        Ok(days)
    }

    async fn review(
        &mut self,
        io: &Io,
        market: &str,
        plan: &Obj,
        id: &str,
        symbol: &str,
        review: &Py<DailyReview>,
    ) -> PyResult<()> {
        let days = self.calendar(io, market, symbol).await?;
        let missing = Python::with_gil(|py| {
            let host = self.host.bind(py);
            let now = self.now.bind(py);
            let today = now
                .call_method1("astimezone", (host.getattr("ZONES")?.get_item(market)?,))?
                .call_method0("date")?;
            let tx = host
                .getattr("ledger")?
                .call_method1("transaction", (&self.connect,))?;
            let complete = with_manager(&tx, |db| plan_complete_days(db, market, id))?;
            let earliest = today.sub(
                host.getattr("timedelta")?
                    .call1((host.getattr("LOOKBACK")?,))?,
            )?;
            review
                .bind(py)
                .call_method1(
                    "schedule",
                    (
                        market,
                        &days,
                        plan.bind(py).get_item("history")?,
                        complete,
                        earliest,
                        today,
                        now.call_method0("timestamp")?,
                        self.long_only,
                        host.getattr("session")?,
                    ),
                )?
                .extract::<Vec<(String, Obj, Obj)>>()
        })?;
        if missing.is_empty() {
            return Ok(());
        }
        let history = self.history(io, symbol, "1d", "regular").await?;
        let daily = Python::with_gil(|py| -> PyResult<_> {
            let mut by_date = HashMap::new();
            for row in history.bind(py).try_iter()? {
                let row = row?;
                by_date.insert(
                    row.get_item("trade_date")?.extract::<String>()?,
                    row.unbind(),
                );
            }
            Ok(by_date)
        })?;
        let mut issues = Vec::new();
        for (day, version, previous) in missing {
            let Some(bar) = daily.get(&day) else {
                issues.push(format!("{day} 缺少日线"));
                continue;
            };
            let request = Python::with_gil(|py| {
                plan_reference_request(version.bind(py), market, true)?
                    .map(|(p, m)| -> PyResult<(String, String)> {
                        Ok((p.extract()?, m.extract()?))
                    })
                    .transpose()
            })?;
            let refs = if let Some((period, mode)) = &request {
                let history = self.history(io, symbol, period, mode).await;
                Python::with_gil(|py| -> PyResult<_> {
                    match history {
                        Ok(rows) => Ok(plan_reference_sessions(
                            rows.bind(py),
                            mode.into_pyobject(py)?.as_any(),
                        )?
                        .unbind()),
                        Err(e) if e.is_instance_of::<PyException>(py) => {
                            Ok(PyList::empty(py).unbind())
                        }
                        Err(e) => Err(e),
                    }
                })?
            } else {
                Python::with_gil(|py| PyList::empty(py).unbind())
            };
            let observation = Python::with_gil(|py| {
                let host = self.host.bind(py);
                let tx = host
                    .getattr("ledger")?
                    .call_method1("transaction", (&self.connect,))?;
                let prior =
                    with_manager(&tx, |db| plan_prior_day(db, market, id, previous.bind(py)))?;
                host.getattr("asyncio")?
                    .call_method1(
                        "to_thread",
                        (
                            host.getattr("observation")?,
                            version,
                            market,
                            &day,
                            &days,
                            bar,
                            refs,
                            previous,
                            prior,
                        ),
                    )
                    .map(Bound::unbind)
            })?;
            let row = io.wait(observation).await?;
            let save = Python::with_gil(|py| {
                let host = self.host.bind(py);
                host.getattr("asyncio")?
                    .call_method1(
                        "to_thread",
                        (
                            host.getattr("store_day")?,
                            &self.connect,
                            market,
                            id,
                            &row,
                            plan.bind(py).get_item("revision")?,
                        ),
                    )
                    .map(Bound::unbind)
            })?;
            io.wait(save).await?;
            if request.is_some()
                && Python::with_gil(|py| -> PyResult<bool> {
                    let row = row.bind(py);
                    Ok(row.get_item("close_stop")?.is_none()
                        || (row.get_item("full_session")?.is_truthy()?
                            && row.get_item("open_stop")?.is_none()))
                })?
            {
                issues.push(format!("{day} 跟随点位待确认"));
            }
        }
        self.report(
            market,
            id,
            review,
            (!issues.is_empty()).then(|| issues.join("、")),
        )
    }

    fn report(
        &self,
        market: &str,
        id: &str,
        review: &Py<DailyReview>,
        message: Option<String>,
    ) -> PyResult<()> {
        Python::with_gil(|py| {
            self.host.bind(py).call_method1(
                "report",
                (
                    &self.connect,
                    market,
                    id,
                    review.getattr(py, "expected")?,
                    message,
                ),
            )?;
            Ok(())
        })
    }

    async fn sweep(mut self, io: &Io, enabled: Obj) -> ResultObj {
        let query = Python::with_gil(|py| {
            self.host
                .bind(py)
                .getattr("asyncio")?
                .call_method1("to_thread", (enabled, &self.connect))
                .map(Bound::unbind)
        })?;
        let result = io.wait(query).await?;
        let plans = Python::with_gil(|py| result.extract::<Vec<(String, Obj)>>(py))?;
        for (market, plan) in plans {
            let selected = Python::with_gil(|py| -> PyResult<_> {
                let p = plan.bind(py);
                if self.long_only {
                    let period = crate::plan_defense::section(p, "details")?
                        .call_method1("get", ("tracking_period",))?;
                    if !period.eq("1w")? && !period.eq("1mo")? {
                        return Ok(None);
                    }
                }
                Ok(Some((
                    p.get_item("id")?.extract::<String>()?,
                    p.get_item("symbol")?.extract::<String>()?,
                    Py::new(py, DailyReview::default())?,
                )))
            })?;
            let Some((id, symbol, review)) = selected else {
                continue;
            };
            if let Err(err) = self.review(io, &market, &plan, &id, &symbol, &review).await {
                Python::with_gil(|py| -> PyResult<()> {
                    if !err.is_instance_of::<PyException>(py) {
                        return Err(err);
                    }
                    self.host.bind(py).getattr("LOG")?.call_method1(
                        "warning",
                        (
                            "Plan daily check %s failed (%s)",
                            &id,
                            err.get_type(py).getattr("__name__")?,
                        ),
                    )?;
                    Ok(())
                })?;
                self.report(
                    &market,
                    &id,
                    &review,
                    Some("行情或交易日历暂不可用，等待重试".into()),
                )?;
            }
        }
        Ok(Python::with_gil(|py| py.None()))
    }
}

#[pyfunction]
pub fn plan_backfill(
    host: Obj,
    connect: Obj,
    calendar: Obj,
    load: Obj,
    now: Obj,
    long_only: bool,
    enabled: Obj,
) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        Backfill {
            host,
            connect,
            calendar,
            load,
            now,
            long_only,
            days: HashMap::new(),
            cache: HashMap::new(),
        }
        .sweep(&io, enabled)
        .await
    })
}

// Use the host event loop's monotonic clock, independent of exchange time zones.
#[pyfunction]
pub fn plan_tracking_worker(host: Obj, tracker: Obj, clock: Obj) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let mut next_long = 0.0;
        let time = || Python::with_gil(|py| clock.bind(py).call_method0("time")?.extract::<f64>());
        loop {
            let tick: PyResult<()> = async {
                let request = Python::with_gil(|py| tracker.call_method0(py, "sweep"))?;
                io.wait(request).await?;
                if time()? >= next_long {
                    let backfill = Python::with_gil(|py| {
                        let kw = PyDict::new(py);
                        kw.set_item("long_only", true)?;
                        let tracker = tracker.bind(py);
                        host.bind(py)
                            .call_method(
                                "sweep",
                                (
                                    tracker.getattr("connect")?,
                                    tracker.getattr("calendar")?,
                                    tracker.getattr("load_bars")?,
                                ),
                                Some(&kw),
                            )
                            .map(Bound::unbind)
                    })?;
                    io.wait(backfill).await?;
                    next_long = time()? + 1800.;
                }
                Ok(())
            }
            .await;
            if let Err(e) = tick {
                Python::with_gil(|py| -> PyResult<()> {
                    if !e.is_instance_of::<PyException>(py) {
                        return Err(e);
                    }
                    let args = PyDict::new(py);
                    args.set_item("exc_info", (e.get_type(py), e.value(py), e.traceback(py)))?;
                    host.bind(py).getattr("LOG")?.call_method(
                        "exception",
                        ("Plan tracking worker failed",),
                        Some(&args),
                    )?;
                    Ok(())
                })?;
            }
            let sleep = Python::with_gil(|py| {
                host.bind(py)
                    .getattr("asyncio")?
                    .call_method1("sleep", (60,))
                    .map(Bound::unbind)
            })?;
            io.wait(sleep).await?;
        }
    })
}
