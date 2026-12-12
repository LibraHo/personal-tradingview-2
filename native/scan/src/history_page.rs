//! Adjacent chart backfill and targeted range fetches. The async host holds the per-series lock
//! from coverage lookup through successful window persistence and the final SQLite read.
use crate::settings::http_error;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict};

enum Page {
    Window {
        start: i64,
        end: i64,
    },
    Older {
        before: i64,
        limit: i64,
        cutoff: i64,
        scan: bool,
        expansion: i64,
        period: String,
        us: bool,
        mode: String,
    },
}

#[pyclass]
pub struct HistoryPage {
    app: Py<PyAny>,
    key: Py<PyAny>,
    page: Page,
    floor: i64,
    verified: bool,
}

fn validate<'py>(
    app: &Bound<'py, PyAny>,
    symbol: &str,
    period: &str,
    mode: &str,
    window: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let py = app.py();
    let options = PyDict::new(py);
    if window {
        options.set_item("fill_history", true)?;
    }
    app.call_method("validate", (symbol, period, mode), Some(&options))
        .map_err(|e| {
            if e.is_instance_of::<PyValueError>(py) {
                http_error(py, 400, Some(&e.value(py).to_string()))
            } else {
                e
            }
        })
}
fn now(app: &Bound<'_, PyAny>) -> PyResult<f64> {
    app.getattr("time")?.call_method0("time")?.extract()
}
fn retention(app: &Bound<'_, PyAny>, period: &str, symbol: &str) -> PyResult<i64> {
    let archive: i64 = app.getattr("HISTORY_LOOKBACK_DAYS")?.extract()?;
    let days: i64 = app
        .call_method1("retention_days", (period, symbol))?
        .extract()?;
    Ok(archive.max(days).saturating_mul(86400))
}

#[pymethods]
impl HistoryPage {
    #[staticmethod]
    fn window(
        app: Bound<'_, PyAny>,
        symbol: &str,
        period: &str,
        mode: &str,
        start: &Bound<'_, PyAny>,
        end: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let py = app.py();
        let key = validate(&app, symbol, period, mode, true)?;
        let invalid = || http_error(py, 400, Some("日期范围无效或超出可配置的历史查询范围"));
        if start.ge(end)?
            || end.sub(start)?.gt(31 * 86400)?
            || end.gt(now(&app)? + 86400.)?
            || start.lt(now(&app)? - retention(&app, period, symbol)? as f64)?
        {
            return Err(invalid());
        }
        let start = start.extract().map_err(|_| invalid())?;
        let end = end.extract().map_err(|_| invalid())?;
        Ok(Self {
            app: app.unbind(),
            key: key.unbind(),
            page: Page::Window { start, end },
            floor: start,
            verified: false,
        })
    }

    #[staticmethod]
    #[allow(clippy::too_many_arguments)]
    fn older(
        app: Bound<'_, PyAny>,
        symbol: &str,
        period: &str,
        mode: &str,
        before: &Bound<'_, PyAny>,
        limit: &Bound<'_, PyAny>,
        scan: bool,
        expansion: i64,
    ) -> PyResult<Self> {
        let py = app.py();
        let key = validate(&app, symbol, period, mode, false)?;
        let invalid = || http_error(py, 400, Some("无效的历史时间"));
        if before.le(0)? || before.gt(now(&app)? as i64 + 86400)? {
            return Err(invalid());
        }
        let before = before.extract().map_err(|_| invalid())?;
        let limit = if limit.lt(1)? {
            1
        } else if limit.gt(2000)? {
            2000
        } else {
            limit.extract()?
        };
        let cutoff = (now(&app)? as i64).saturating_sub(retention(&app, period, symbol)?);
        Ok(Self {
            app: app.unbind(),
            key: key.unbind(),
            page: Page::Older {
                before,
                limit,
                cutoff,
                scan,
                expansion,
                period: period.into(),
                mode: mode.into(),
                us: symbol.starts_with("US."),
            },
            floor: cutoff,
            verified: false,
        })
    }

    fn terminal<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyDict>>> {
        if let Page::Older { before, cutoff, .. } = self.page {
            if before <= cutoff {
                let data = PyDict::new(py);
                data.set_item("bars", pyo3::types::PyList::empty(py))?;
                data.set_item("next_before", before)?;
                data.set_item("has_more", false)?;
                return Ok(Some(data));
            }
        }
        Ok(None)
    }
    fn lock<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let app = self.app.bind(py);
        let lock = app.getattr("asyncio")?.call_method0("Lock")?;
        app.getattr("fetch_locks")?
            .call_method1("setdefault", (self.key.bind(py), lock))
    }
    fn load(slf: Py<Self>) -> crate::scan_io::ScanRequest {
        crate::scan_io::ScanRequest::new(move |io| async move {
            let probe = Python::with_gil(|py| slf.borrow(py).coverage(py).map(Bound::unbind))?;
            let covered = io.wait(probe).await?;
            let fetch = Python::with_gil(|py| {
                slf.borrow_mut(py)
                    .fetch(py, covered.bind(py))
                    .map(|v| v.map(Bound::unbind))
            })?;
            if let Some(fetch) = fetch {
                if let Err(error) = io.wait(fetch).await {
                    return Python::with_gil(|py| {
                        let mapped = slf.borrow(py).failed(error.value(py).as_any())?;
                        mapped.set_cause(py, Some(error));
                        Err(mapped)
                    });
                }
                Python::with_gil(|py| slf.borrow(py).remember(py))?;
            }
            let read = Python::with_gil(|py| slf.borrow(py).read(py).map(Bound::unbind))?;
            let rows = io.wait(read).await?;
            Python::with_gil(|py| Ok(slf.borrow(py).result(rows.bind(py))?.into_any().unbind()))
        })
    }
    fn coverage<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let app = self.app.bind(py);
        let native = app.getattr("native_cache")?;
        let (start, end, scan) = match self.page {
            Page::Window { start, end } => (start, end, false),
            Page::Older { before, scan, .. } => (before - 1, before - 1, scan),
        };
        let key = app.call_method1("cache_key", (self.key.bind(py),))?;
        let since = if scan { 0. } else { now(app)? - 86400. };
        app.getattr("asyncio")?.call_method1(
            "to_thread",
            (
                native.getattr("covering_start")?,
                app.getattr("DB")?,
                key,
                start,
                end,
                since,
                native.getattr("database_error")?,
            ),
        )
    }
    fn fetch<'py>(
        &mut self,
        py: Python<'py>,
        covered: &Bound<'py, PyAny>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        if !covered.is_none() {
            self.floor = covered.extract()?;
            self.verified = true;
            return Ok(None);
        }
        let app = self.app.bind(py);
        let key = self.key.bind(py);
        let zone = app.getattr(
            if key
                .get_item(0)?
                .call_method1("startswith", ("US.",))?
                .is_truthy()?
            {
                "ET"
            } else {
                "CN_TZ"
            },
        )?;
        let datetime = app.getattr("datetime")?;
        let date = |ts: i64| {
            datetime
                .call_method1("fromtimestamp", (ts, &zone))?
                .call_method0("date")
        };
        let (days, last) = match &self.page {
            Page::Window { start, end } => {
                let first = date(*start)?;
                let last = date(*end)?;
                (
                    last.sub(first)?.getattr("days")?.extract::<i64>()? + 1,
                    last,
                )
            }
            Page::Older {
                before,
                cutoff,
                limit,
                scan,
                expansion,
                mode,
                period,
                us,
            } => {
                let last = date(*before)?;
                let days = app.getattr("native_cache")?.call_method1(
                    "history_page_days",
                    (
                        period,
                        *us,
                        mode,
                        *limit,
                        *scan,
                        *expansion,
                        (*before - *cutoff) / 86400 + 1,
                    ),
                )?;
                let span = app.call_method1("timedelta", (&days,))?;
                let first = last.sub(span)?;
                self.floor = datetime
                    .call_method1(
                        "combine",
                        (first, datetime.getattr("min")?.call_method0("time")?, zone),
                    )?
                    .call_method0("timestamp")?
                    .extract::<f64>()? as i64;
                (days.extract()?, last)
            }
        };
        Ok(Some(app.getattr("asyncio")?.call_method1(
            "to_thread",
            (
                app.getattr("market_data")?.getattr("history")?,
                key,
                days,
                last,
            ),
        )?))
    }
    fn failed(&self, error: &Bound<'_, PyAny>) -> PyResult<PyErr> {
        let prefix = match self.page {
            Page::Window { .. } => "目标日期行情暂不可用",
            Page::Older { .. } => "历史 K 线暂不可用",
        };
        Ok(http_error(
            error.py(),
            503,
            Some(&format!("{prefix}：{}", error.str()?)),
        ))
    }
    fn remember(&self, py: Python<'_>) -> PyResult<()> {
        let (start, end) = match self.page {
            Page::Window { start, end } => (start, end),
            Page::Older { before, .. } => (self.floor, before),
        };
        self.app
            .bind(py)
            .call_method1("remember_history_window", (self.key.bind(py), start, end))?;
        Ok(())
    }
    fn read<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let app = self.app.bind(py);
        let key = self.key.bind(py);
        let runtime = app.getattr("asyncio")?;
        match self.page {
            Page::Window { start, end } => {
                let kwargs = PyDict::new(py);
                kwargs.set_item("through", end)?;
                runtime.call_method(
                    "to_thread",
                    (app.getattr("_read_cached_bars")?, key, start),
                    Some(&kwargs),
                )
            }
            Page::Older { before, limit, .. } => runtime.call_method1(
                "to_thread",
                (app.getattr("read_bars_before")?, key, before, limit),
            ),
        }
    }
    fn result<'py>(&self, rows: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
        let py = rows.py();
        let out = PyDict::new(py);
        if let Page::Older { cutoff, .. } = self.page {
            let bars = pyo3::types::PyList::empty(py);
            for row in rows.try_iter()? {
                let row = row?;
                if row.get_item("time")?.ge(self.floor)? {
                    bars.append(row)?;
                }
            }
            let cursor = if !bars.is_empty() {
                bars.get_item(0)?.get_item("time")?
            } else {
                let stamp = if self.verified {
                    cutoff.max(self.floor)
                } else {
                    self.floor
                };
                stamp.into_pyobject(py)?.into_any()
            };
            out.set_item("bars", bars)?;
            out.set_item("next_before", &cursor)?;
            out.set_item("has_more", cursor.gt(cutoff)?)?;
        } else {
            out.set_item("bars", rows)?;
        }
        Ok(out)
    }
}
