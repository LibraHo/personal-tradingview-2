//! Historic K-line request budgets, refresh admission, failure receipts and chart responses.
use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict, IntoPyObjectExt};
type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn history_days<'py>(
    app: &Obj<'py>,
    period: &str,
    symbol: &str,
    retention: bool,
) -> PyResult<Obj<'py>> {
    let mainland = symbol.starts_with("SH.") || symbol.starts_with("SZ.");
    let intraday = if retention {
        "RETENTION_DAYS"
    } else {
        "DEFAULT_DAYS"
    };
    let daily = if retention {
        "DAILY_RETENTION_DAYS"
    } else {
        "DAILY_HISTORY_DAYS"
    };
    let attr = |key| app.getattr(key);
    if mainland && matches!(period, "60m" | "120m") {
        let regular = attr(intraday)?;
        let hourly = attr("CN_VOLUME_HISTORY_DAYS")?;
        return Ok(if hourly.gt(&regular)? {
            hourly
        } else {
            regular
        });
    }
    if mainland && period == "240m" {
        return attr(daily);
    }
    if !retention && matches!(period, "15m" | "30m" | "60m" | "120m" | "240m") {
        let default = attr("DEFAULT_DAYS")?;
        let after = if default.ge(30)? {
            default
        } else {
            30.into_bound_py_any(app.py())?
        };
        let ceiling = attr("RETENTION_DAYS")?;
        return Ok(if after.lt(&ceiling)? { after } else { ceiling });
    }
    attr(match period {
        "1d" => daily,
        "1w" | "1mo" if retention => "LONG_RETENTION_DAYS",
        "1w" => "WEEKLY_HISTORY_DAYS",
        "1mo" => "MONTHLY_HISTORY_DAYS",
        _ => intraday,
    })
}

#[pyfunction]
pub fn history_refresh_span<'py>(
    app: &Obj<'py>,
    key: &Obj<'py>,
    days: &Obj<'py>,
    known: &Obj<'py>,
    latest: &Obj<'py>,
    success: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    if known.is_truthy()? && days.gt(known)? || latest.is_none() && !known.is_truthy()? {
        return Ok(days.clone());
    }
    let reference = if latest.is_none() { success } else { latest };
    let symbol = key.get_item(0)?;
    let zone = app.getattr(
        if symbol.call_method1("startswith", ("US.",))?.is_truthy()? {
            "ET"
        } else {
            "CN_TZ"
        },
    )?;
    let datetime = app.getattr("datetime")?;
    let today = datetime
        .call_method1("now", (&zone,))?
        .call_method0("date")?;
    let last = datetime
        .call_method1("fromtimestamp", (reference, zone))?
        .call_method0("date")?;
    let missing = today.sub(last)?.getattr("days")?.add(2)?;
    let overlap = if missing.gt(2)? {
        missing
    } else {
        2.into_bound_py_any(app.py())?
    };
    Ok(if overlap.lt(days)? {
        overlap
    } else {
        days.clone()
    })
}

#[pyfunction]
pub fn history_needs_refresh(
    app: &Obj<'_>,
    key: &Obj<'_>,
    days: &Obj<'_>,
    known: &Obj<'_>,
    success: &Obj<'_>,
) -> PyResult<bool> {
    let saved = app.getattr("last_fetch")?;
    let time = app.getattr("time")?;
    let series = app.call_method1("cache_key", (key,))?;
    let age = if saved.contains(&series)? {
        time.call_method0("monotonic")?
            .sub(saved.get_item(&series)?)?
    } else {
        time.call_method0("time")?.sub(success)?
    };
    Ok(!known.is_truthy()? || age.gt(app.getattr("REFRESH")?)? || days.gt(known)?)
}

/// Returns (fetch provider history, existing failure) after the series lock is acquired.
#[pyfunction]
pub fn history_admit<'py>(
    app: &Obj<'py>,
    key: &Obj<'py>,
    days: &Obj<'py>,
    known: &Obj<'py>,
    success: &Obj<'py>,
    force: bool,
    started: f64,
) -> PyResult<(bool, Obj<'py>)> {
    let none = app.py().None().into_bound(app.py());
    if !app
        .call_method1("history_needs_refresh", (key, days, known, success))?
        .is_truthy()?
    {
        if !force {
            return Ok((false, none));
        }
        let saved = app.call_method1("cache_key", (key,))?;
        if app
            .getattr("last_fetch")?
            .call_method1("get", (saved, 0))?
            .ge(started)?
        {
            return Ok((false, none));
        }
    }
    let series = app.call_method1("cache_key", (key,))?;
    let failure = app
        .getattr("history_failures")?
        .call_method1("get", (series,))?;
    if failure.is_truthy()? {
        let stamp = failure.get_item(0)?;
        if stamp.gt(started - 15.)? && (!force || stamp.ge(started)?) {
            return Ok((false, failure));
        }
    }
    Ok((true, none))
}

#[pyfunction]
pub fn history_receipt<'py>(
    app: &Obj<'py>,
    key: &Obj<'py>,
    error: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    let now = app.getattr("time")?.call_method0("monotonic")?;
    let failures = app.getattr("history_failures")?;
    if error.is_none() {
        app.getattr("last_fetch")?
            .set_item(app.call_method1("cache_key", (key,))?, now)?;
        failures.call_method1("pop", (app.call_method1("cache_key", (key,))?, py.None()))?;
        return Ok(py.None().into_bound(py));
    }
    let expired = now.sub(15)?;
    let mut removed = Vec::new();
    for entry in failures.call_method0("items")?.try_iter()? {
        let entry = entry?;
        if entry.get_item(1)?.get_item(0)?.le(&expired)? {
            removed.push(entry.get_item(0)?);
        }
    }
    for series in removed {
        failures.del_item(series)?;
    }
    let code = if error.is_instance(&app.getattr("QuotePermissionError")?)? {
        "permission_denied"
    } else {
        "quote_unavailable"
    };
    let series = app.call_method1("cache_key", (key,))?;
    failures.set_item(&series, (now, code, error.str()?))?;
    failures.get_item(series)
}

#[derive(Clone, Copy)]
enum Stage {
    Start,
    Checkpoint,
    Preview,
    Refresh,
    Rows,
    Done,
}

/// The host only awaits the I/O returned by step. Keeping the decision and response
/// here lets scans and HTTP clients share cache hits, stale previews and upstream errors.
#[pyclass]
pub struct BarsRequest {
    app: Py<PyAny>,
    key: Py<PyAny>,
    symbol: Py<PyAny>,
    days: Py<PyAny>,
    limit: Py<PyAny>,
    refresh: bool,
    prefer: bool,
    stage: Stage,
    known: Option<Py<PyAny>>,
    success: Option<Py<PyAny>>,
    failure: Option<Py<PyAny>>,
}

#[pymethods]
impl BarsRequest {
    #[new]
    fn new(
        app: &Obj<'_>,
        symbol: &Obj<'_>,
        period: &Obj<'_>,
        mode: &Obj<'_>,
        days: &Obj<'_>,
        limit: &Obj<'_>,
        refresh: bool,
        prefer_cache: bool,
    ) -> PyResult<Self> {
        let py = app.py();
        let key = match app.call_method1("validate", (symbol, period, mode)) {
            Ok(key) => key,
            Err(error) if error.is_instance_of::<PyValueError>(py) => {
                return Err(PyErr::from_value(
                    app.call_method1("HTTPException", (400, error.value(py).str()?))?,
                ));
            }
            Err(error) => return Err(error),
        };
        let request = if days.is_none() {
            app.call_method1("default_history_days", (period, symbol))?
        } else {
            days.clone()
        };
        let positive = if request.lt(1)? {
            1.into_bound_py_any(py)?
        } else {
            request
        };
        let retention = app.call_method1("retention_days", (period, symbol))?;
        let days = if retention.lt(&positive)? {
            retention
        } else {
            positive
        };
        let limit = if limit.lt(1)? {
            1.into_bound_py_any(py)?
        } else if limit.gt(10000)? {
            10000.into_bound_py_any(py)?
        } else {
            limit.clone()
        };
        Ok(Self {
            app: app.clone().unbind(),
            key: key.unbind(),
            symbol: symbol.clone().unbind(),
            days: days.unbind(),
            limit: limit.unbind(),
            refresh,
            prefer: prefer_cache,
            stage: Stage::Start,
            known: None,
            success: None,
            failure: None,
        })
    }

    fn step<'py>(&mut self, py: Python<'py>, value: &Obj<'py>) -> PyResult<(bool, Obj<'py>)> {
        let app = self.app.bind(py);
        let key = self.key.bind(py);
        let days = self.days.bind(py);
        let limit = self.limit.bind(py);
        let runtime = app.getattr("asyncio")?;
        let read =
            || runtime.call_method1("to_thread", (app.getattr("read_bars")?, key, days, limit));
        let refresh = || app.call_method1("refresh_history", (key, days, self.refresh));
        match self.stage {
            Stage::Start if self.prefer => {
                self.stage = Stage::Checkpoint;
                Ok((
                    false,
                    runtime.call_method1("to_thread", (app.getattr("sync_state")?, key))?,
                ))
            }
            Stage::Start => {
                self.stage = Stage::Refresh;
                Ok((false, refresh()?))
            }
            Stage::Checkpoint => {
                self.known = Some(value.get_item(0)?.unbind());
                self.success = Some(value.get_item(1)?.unbind());
                self.stage = Stage::Preview;
                Ok((false, read()?))
            }
            Stage::Preview if !value.is_truthy()? => {
                self.stage = Stage::Refresh;
                Ok((false, refresh()?))
            }
            Stage::Preview => {
                let success = self.success.as_ref().unwrap().bind(py);
                let stale = self.refresh
                    || app
                        .call_method1(
                            "history_needs_refresh",
                            (key, days, self.known.as_ref().unwrap().bind(py), success),
                        )?
                        .is_truthy()?;
                let failure = app
                    .getattr("history_failures")?
                    .call_method1("get", (app.call_method1("cache_key", (key,))?,))?;
                let out = PyDict::new(py);
                out.set_item("bars", value)?;
                out.set_item("stale", stale)?;
                if stale
                    && !self.refresh
                    && failure.is_truthy()?
                    && failure
                        .get_item(0)?
                        .gt(app.getattr("time")?.call_method0("monotonic")?.sub(15)?)?
                {
                    out.set_item("error", failure.get_item(2)?)?;
                    out.set_item("error_code", failure.get_item(1)?)?;
                } else {
                    out.set_item("revalidate", stale)?;
                }
                out.set_item("source", "nas_cache")?;
                out.set_item("last_success", success)?;
                self.stage = Stage::Done;
                Ok((true, out.into_any()))
            }
            Stage::Refresh => {
                self.failure = Some(value.clone().unbind());
                self.stage = Stage::Rows;
                Ok((false, read()?))
            }
            Stage::Rows => {
                let failure = self.failure.as_ref().unwrap().bind(py);
                let failed = failure.is_truthy()?;
                if failed && !value.is_truthy()? {
                    let source = app
                        .getattr("market_data")?
                        .call_method1("for_market", (self.symbol.bind(py),))?
                        .getattr("provider")?
                        .getattr("source_id")?;
                    return Err(PyErr::from_value(app.call_method1(
                        "HTTPException",
                        (
                            503,
                            format!("{source} 行情不可用：{}", failure.get_item(2)?),
                        ),
                    )?));
                }
                let out = PyDict::new(py);
                out.set_item("bars", value)?;
                out.set_item("stale", failed)?;
                if failed {
                    out.set_item("error", failure.get_item(2)?)?;
                    out.set_item("error_code", failure.get_item(1)?)?;
                }
                out.set_item("source", "nas_cache")?;
                self.stage = Stage::Done;
                Ok((true, out.into_any()))
            }
            Stage::Done => Err(PyValueError::new_err("history request already completed")),
        }
    }
}
