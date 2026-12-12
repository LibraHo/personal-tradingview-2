//! Source selection, cache read and provider tail recovery for a complete scan history load.
use crate::{
    scan_boundaries::scan_history_limits,
    scan_cache_coverage::ScanCacheCoverage,
    scan_tail::{scan_check_tail, ScanTail},
};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList},
};
type Obj<'py> = Bound<'py, PyAny>;

pub(super) fn optional<'py>(obj: &Obj<'py>, name: &str) -> PyResult<Obj<'py>> {
    match obj.getattr(name) {
        Ok(value) => Ok(value),
        Err(err) if err.is_instance_of::<pyo3::exceptions::PyAttributeError>(obj.py()) => {
            Ok(obj.py().None().into_bound(obj.py()))
        }
        Err(err) => Err(err),
    }
}

pub struct ScanLoadPlan {
    main: Py<PyAny>,
    feed: Py<PyAny>,
    symbol: String,
    period: String,
    mode: String,
    source: String,
    aggregate: Py<PyAny>,
    live: bool,
    end: Py<PyAny>,
}

impl ScanLoadPlan {
    fn new(
        main: &Obj<'_>,
        symbol: String,
        period: String,
        live: bool,
        mut mode: String,
        end: &Obj<'_>,
        select: &Obj<'_>,
        clock: &Obj<'_>,
    ) -> PyResult<Self> {
        if !matches!(mode.as_str(), "regular" | "extended" | "all") {
            return Err(PyValueError::new_err("行情时段无效"));
        }
        let us = symbol.starts_with("US.");
        if !us && mode != "regular" {
            return Err(PyValueError::new_err("A 股仅支持常规交易时段"));
        }
        if !period.ends_with('m') {
            mode = "regular".into();
        }
        let feed = select.call1((optional(main, "market_data")?, &symbol, "history"))?;
        if mode == "all"
            && feed.is_truthy()?
            && optional(&feed.getattr("provider")?, "overnight")?
                .is(&false.into_pyobject(main.py())?)
        {
            return Err(PyValueError::new_err("当前美股行情源未启用隔夜行情"));
        }
        let aggregate = if us && matches!(period.as_str(), "120m" | "240m") {
            if feed.is_truthy()? {
                feed.getattr("provider")?
                    .getattr("source_id")?
                    .eq("opend")?
                    .into_pyobject(main.py())?
                    .to_owned()
                    .into_any()
            } else {
                feed.clone()
            }
        } else {
            false.into_pyobject(main.py())?.to_owned().into_any()
        };
        let source = if aggregate.is_truthy()? {
            "60m".to_owned()
        } else {
            period.clone()
        };
        if !end.is_none() && clock.call0()?.ge(end)? {
            return Err(PyValueError::new_err("已到监控时段结束时间"));
        }
        Ok(Self {
            main: main.clone().unbind(),
            feed: feed.unbind(),
            symbol,
            period,
            mode,
            source,
            aggregate: aggregate.unbind(),
            live,
            end: end.clone().unbind(),
        })
    }

    fn status_request<'py>(
        &self,
        py: Python<'py>,
        to_thread: &Obj<'py>,
    ) -> PyResult<Option<Obj<'py>>> {
        let feed = self.feed.bind(py);
        if feed.is_truthy()? {
            let reader = optional(&feed.getattr("provider")?, "history_status")?;
            if reader.is_truthy()? {
                return Ok(Some(to_thread.call1((reader, &self.symbol))?));
            }
        }
        Ok(None)
    }

    fn check_status(&self, status: &Obj<'_>) -> PyResult<()> {
        if status.call_method1("get", ("stale",))?.is_truthy()? {
            let reason = status.call_method1("get", ("history_notice",))?;
            let reason = if reason.is_truthy()? {
                reason
            } else {
                status.call_method1("get", ("error",))?
            };
            let reason = if reason.is_truthy()? {
                reason
            } else {
                self.feed
                    .bind(status.py())
                    .getattr("provider")?
                    .getattr("source_id")?
            };
            return Err(PyValueError::new_err(format!("行情过期：{reason}")));
        }
        Ok(())
    }

    fn calendar<'py>(
        &self,
        days: &Obj<'py>,
        row_factory: &Obj<'py>,
        clock: &Obj<'py>,
    ) -> PyResult<ScanLoadWindow> {
        if !days.is_truthy()? {
            return Err(PyValueError::new_err("缺少交易日历，无法确认最新收线"));
        }
        let py = days.py();
        let main = self.main.bind(py);
        let rows = row_factory.call1((
            main,
            &self.symbol,
            &self.period,
            &self.mode,
            &self.source,
            self.aggregate.bind(py),
            days,
            self.end.bind(py),
        ))?;
        let now = clock.call0()?.extract()?;
        let (expires, required, native_due) = scan_history_limits(
            py,
            days.as_any(),
            &self.symbol,
            &self.period,
            &self.source,
            &self.mode,
            now,
            self.live,
        )?;
        rows.setattr("valid_until", expires)?;
        Ok(ScanLoadWindow {
            main: main.clone().unbind(),
            rows: rows.unbind(),
            days: days.downcast::<PyDict>()?.clone().unbind(),
            clock: clock.clone().unbind(),
            symbol: self.symbol.clone(),
            source: self.source.clone(),
            period: self.period.clone(),
            mode: self.mode.clone(),
            required,
            native_due,
            now,
            live: self.live,
            aggregate: self.aggregate.bind(py).is_truthy()?,
        })
    }
}

pub struct ScanLoadWindow {
    main: Py<PyAny>,
    rows: Py<PyAny>,
    days: Py<PyDict>,
    clock: Py<PyAny>,
    symbol: String,
    source: String,
    period: String,
    mode: String,
    required: Option<f64>,
    native_due: Option<f64>,
    now: f64,
    live: bool,
    aggregate: bool,
}
impl ScanLoadWindow {
    fn sync_request<'py>(
        &self,
        py: Python<'py>,
        to_thread: &Obj<'py>,
    ) -> PyResult<Option<Obj<'py>>> {
        let main = self.main.bind(py);
        if !main.hasattr("sync_state")? {
            return Ok(None);
        }
        Ok(Some(to_thread.call1((
            main.getattr("sync_state")?,
            (&self.symbol, &self.source, &self.mode),
        ))?))
    }
    fn cache(&self, py: Python<'_>, latest: Option<f64>) -> PyResult<ScanTail> {
        let main = self.main.bind(py);
        let retention = if main.hasattr("retention_days")? {
            main.call_method1("retention_days", (&self.source, &self.symbol))?
                .extract()?
        } else {
            None
        };
        ScanTail::new(
            &self.symbol,
            &self.period,
            self.now,
            self.required,
            self.native_due,
            latest,
            retention,
        )
    }
    fn read<'py>(
        &self,
        py: Python<'py>,
        tail: &ScanTail,
        known: i64,
        latest: Option<f64>,
        to_thread: &Obj<'py>,
    ) -> PyResult<Option<Obj<'py>>> {
        let main = self.main.bind(py);
        if !main.hasattr("read_bars")? {
            return Ok(None);
        }
        let reader = if main.hasattr("read_scan_bars")? {
            main.getattr("read_scan_bars")?
        } else {
            main.getattr("read_bars")?
        };
        Ok(Some(to_thread.call1((
            reader,
            (&self.symbol, &self.source, &self.mode),
            tail.read_days(known, latest),
            10000,
        ))?))
    }
    fn coverage(&self, py: Python<'_>) -> PyResult<ScanCacheCoverage> {
        ScanCacheCoverage::new(
            self.days.bind(py),
            &self.symbol,
            &self.period,
            &self.mode,
            self.now,
            self.live,
            self.aggregate,
            self.required,
            self.native_due,
        )
    }
    fn reusable(
        &self,
        py: Python<'_>,
        tail: &ScanTail,
        coverage: &ScanCacheCoverage,
        success: &Obj<'_>,
        initial: bool,
    ) -> PyResult<bool> {
        let main = self.main.bind(py);
        let rows = self.rows.bind(py);
        let live_open = initial && tail.session_open(self.days.bind(py), &self.mode)? && self.live;
        Ok(coverage.current(
            rows.downcast::<PyList>()?,
            rows.getattr("native")?.downcast::<PyDict>()?,
            main.hasattr("read_scan_bars")?,
            self.clock.bind(py),
        )? && tail.reusable(success.extract()?, live_open, main)?)
    }
    fn fetch<'py>(&self, py: Python<'py>, tail: &ScanTail, attempt: usize) -> PyResult<Obj<'py>> {
        let main = self.main.bind(py);
        if main.hasattr("scan_tail")? {
            main.call_method1(
                "scan_tail",
                (&self.symbol, &self.source, &self.mode, tail.tail_days),
            )
        } else {
            main.call_method1(
                "bars",
                (
                    &self.symbol,
                    &self.source,
                    &self.mode,
                    tail.tail_days,
                    10000,
                    attempt > 0 || self.rows.bind(py).is_truthy()?,
                ),
            )
        }
    }
    fn check_tail(&self, py: Python<'_>, payload: &Obj<'_>) -> PyResult<()> {
        scan_check_tail(payload, &self.rows.bind(py).getattr("scope")?)
    }
    fn advance(&self, py: Python<'_>) -> PyResult<()> {
        let rows = self.rows.bind(py);
        let native = rows.getattr("native")?;
        if native.is_truthy()? {
            rows.setattr(
                "cursor",
                py.import("builtins")?.call_method1("min", (native,))?,
            )?;
        }
        Ok(())
    }
    fn exhausted(&self, tail: &ScanTail) -> PyResult<()> {
        tail.exhausted(self.required, &self.period)
    }
}

use crate::scan_io::{Io, ScanRequest};

#[pyfunction]
pub fn scan_load(
    service: Py<PyAny>,
    app: Py<PyAny>,
    symbol: String,
    period: String,
    live: bool,
    mode: String,
    end: &Obj<'_>,
) -> PyResult<ScanRequest> {
    let py = end.py();
    let module = app.bind(py);
    let clock = module.getattr("time")?.getattr("time")?;
    let plan = ScanLoadPlan::new(
        &service.bind(py).getattr("main")?,
        symbol,
        period,
        live,
        mode,
        end,
        &module.getattr("select_feed")?,
        &clock,
    )?;
    let thread = module.getattr("asyncio")?.getattr("to_thread")?.unbind();
    let clock = clock.unbind();
    Ok(ScanRequest::new(move |io| async move {
        let status = Python::with_gil(|py| {
            plan.status_request(py, thread.bind(py))
                .map(|v| v.map(Bound::unbind))
        })?;
        if let Some(status) = status {
            let value = io.wait(status).await?;
            Python::with_gil(|py| plan.check_status(value.bind(py)))?;
        }
        let pending = Python::with_gil(|py| {
            thread
                .bind(py)
                .call1((
                    service.bind(py).getattr("calendar")?.getattr("days")?,
                    &plan.symbol,
                ))
                .map(Bound::unbind)
        })?;
        let days = io.wait(pending).await?;
        let window = Python::with_gil(|py| {
            plan.calendar(
                days.bind(py),
                &app.bind(py).getattr("ScanBars")?,
                clock.bind(py),
            )
        })?;
        window.load(&io, &thread, &app).await
    }))
}

impl ScanLoadWindow {
    async fn sync_state(
        &self,
        io: &Io,
        thread: &Py<PyAny>,
    ) -> PyResult<(i64, Py<PyAny>, Option<f64>)> {
        let pending = Python::with_gil(|py| {
            self.sync_request(py, thread.bind(py))
                .map(|v| v.map(Bound::unbind))
        })?;
        match pending {
            None => {
                Python::with_gil(|py| Ok((0, 0_i64.into_pyobject(py)?.into_any().unbind(), None)))
            }
            Some(pending) => {
                let value = io.wait(pending).await?;
                Python::with_gil(|py| value.extract(py))
            }
        }
    }

    async fn merge(&self, io: &Io, bars: Py<PyAny>) -> PyResult<()> {
        let pending = Python::with_gil(|py| {
            self.rows
                .bind(py)
                .call_method1("merge", (bars,))
                .map(Bound::unbind)
        })?;
        io.wait(pending).await?;
        Ok(())
    }

    async fn request_tail(&self, io: &Io, tail: &ScanTail, attempt: usize) -> PyResult<Py<PyAny>> {
        let pending = Python::with_gil(|py| self.fetch(py, tail, attempt).map(Bound::unbind))?;
        let payload = io.wait(pending).await?;
        Python::with_gil(|py| self.check_tail(py, payload.bind(py)))?;
        Ok(payload)
    }

    async fn load(self, io: &Io, thread: &Py<PyAny>, app: &Py<PyAny>) -> PyResult<Py<PyAny>> {
        let (known, success, latest) = self.sync_state(io, thread).await?;
        let tail = Python::with_gil(|py| self.cache(py, latest))?;
        let cached = Python::with_gil(|py| {
            self.read(py, &tail, known, latest, thread.bind(py))
                .map(|v| v.map(Bound::unbind))
        })?;
        if let Some(cached) = cached {
            self.merge(io, io.wait(cached).await?).await?;
        }
        let coverage = Python::with_gil(|py| self.coverage(py))?;
        if Python::with_gil(|py| self.reusable(py, &tail, &coverage, success.bind(py), true))? {
            return Ok(self.rows);
        }

        for attempt in 0..2 {
            Python::with_gil(|py| self.rows.bind(py).call_method0("check").map(|_| ()))?;
            // Only provider or revision failures are retried. A bad merge must propagate.
            let payload = match self.request_tail(io, &tail, attempt).await {
                Ok(reply) => reply,
                Err(err)
                    if attempt == 0
                        && Python::with_gil(|py| {
                            err.is_instance_of::<pyo3::exceptions::PyException>(py)
                        }) =>
                {
                    let delay = Python::with_gil(|py| {
                        app.bind(py)
                            .getattr("asyncio")?
                            .call_method1("sleep", (3.2,))
                            .map(Bound::unbind)
                    })?;
                    io.wait(delay).await?;
                    continue;
                }
                Err(err) => return Err(err),
            };
            let bars = Python::with_gil(|py| payload.bind(py).get_item("bars").map(Bound::unbind))?;
            self.merge(io, bars).await?;
            Python::with_gil(|py| self.advance(py))?;
            let (_, success, _) = self.sync_state(io, thread).await?;
            if Python::with_gil(|py| self.reusable(py, &tail, &coverage, success.bind(py), false))?
            {
                return Ok(self.rows);
            }
        }
        self.exhausted(&tail)?;
        Ok(Python::with_gil(|py| py.None()))
    }
}
