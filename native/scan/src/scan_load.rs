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

fn optional<'py>(obj: &Obj<'py>, name: &str) -> PyResult<Obj<'py>> {
    match obj.getattr(name) {
        Ok(value) => Ok(value),
        Err(err) if err.is_instance_of::<pyo3::exceptions::PyAttributeError>(obj.py()) => {
            Ok(obj.py().None().into_bound(obj.py()))
        }
        Err(err) => Err(err),
    }
}

#[pyclass]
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

#[pymethods]
impl ScanLoadPlan {
    #[new]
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

#[pyclass]
pub struct ScanLoadWindow {
    main: Py<PyAny>,
    #[pyo3(get)]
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
#[pymethods]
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
    #[pyo3(signature=(tail,known,latest,to_thread))]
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
