//! Scope reads, writes and live bars to one provider, adjustment and revision.
//! The host pins the selected key in a task-local ContextVar across awaits.
use crate::{market_routes::attr, settings::http_error};
use pyo3::{prelude::*, types::PyDict, IntoPyObjectExt};
type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn history_scope<'py>(
    app: &Obj<'py>,
    symbol: &Obj<'py>,
    period: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    let pinned = app.getattr("_scope")?.call_method0("get")?;
    if !pinned.is_none() {
        return Ok(pinned);
    }
    let market = app.getattr("market_data")?;
    let meta = market.call_method1("metadata", (symbol, period))?;
    let basis = meta.get_item("adjustment")?;
    let mut source = meta.get_item("provider")?.extract::<String>()?;
    if meta.get_item("live_supported")?.is_truthy()? {
        let live = meta.get_item("live_provider")?.extract::<String>()?;
        if live != source {
            source.push('~');
            source.push_str(&live);
        }
    }
    let upper = symbol.call_method0("upper")?;
    let revision = if basis.eq("qfq")? {
        if let Ok(date) = std::env::var("NAS_MARKET_SNAPSHOT_DATE") {
            date
        } else {
            let zone = if upper.call_method1("startswith", ("US.",))?.is_truthy()? {
                "ET"
            } else {
                "CN_TZ"
            };
            app.getattr("datetime")?
                .call_method1("now", (app.getattr(zone)?,))?
                .call_method0("date")?
                .str()?
                .to_string()
        }
    } else {
        "stable".into()
    };
    let provider = market
        .call_method1("for_market", (symbol,))?
        .getattr("provider")?;
    let mut prefix = String::new();
    if let Some(callback) = attr(&provider, "cache_revision")? {
        if callback.is_truthy()? {
            let value = callback.call1((upper, period))?;
            if value.is_truthy()? {
                prefix = format!("{}-", value.str()?);
            }
        }
    }
    format!("{source}/{}/{prefix}{revision}", basis.str()?).into_bound_py_any(py)
}

#[pyfunction]
pub fn history_prices<'py>(
    market: &Obj<'py>,
    symbol: &Obj<'py>,
    adjustment: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = market.py();
    if adjustment.is_none() {
        return py.import("contextlib")?.call_method0("nullcontext");
    }
    let feed = market.call_method1("for_market", (symbol,))?;
    if !adjustment.eq("none")?
        || !feed
            .getattr("provider")?
            .getattr("adjustments")?
            .contains(adjustment)?
    {
        return Err(http_error(
            py,
            422,
            Some("当前历史行情源不支持指定的复权口径"),
        ));
    }
    feed.call_method1("using_adjustment", (adjustment,))
}

/// Return only the optional blocking archive operation. Provider metadata is
/// resolved while the original price basis and task-local scope are active.
#[pyfunction]
pub fn history_metadata<'py>(
    market: &Obj<'py>,
    result: &Obj<'py>,
    symbol: &Obj<'py>,
    period: &Obj<'py>,
    scope: &Obj<'py>,
) -> PyResult<Option<(Obj<'py>, Obj<'py>, Obj<'py>)>> {
    if !result.is_instance_of::<PyDict>() {
        return Ok(None);
    }
    result.call_method1(
        "update",
        (market.call_method1("metadata", (symbol, period))?,),
    )?;
    result.set_item("series_revision", scope)?;
    if !result.contains("bars")? {
        return Ok(None);
    }
    let provider = market
        .call_method1("for_market", (symbol,))?
        .getattr("provider")?;
    let Some(read) = attr(&provider, "history_status")? else {
        return Ok(None);
    };
    if !read.is_truthy()? {
        return Ok(None);
    }
    Ok(Some((provider, read, symbol.call_method0("upper")?)))
}

#[pyfunction]
pub fn history_freshness(result: &Obj<'_>, provider: &Obj<'_>, info: &Obj<'_>) -> PyResult<()> {
    if info.is_none() {
        result.set_item("stale", true)?;
        let source = provider.getattr("source_id")?;
        return result.set_item(
            "history_notice",
            format!("{} 无法确认历史数据更新时间", source.str()?),
        );
    }
    let stale = result.call_method1("get", ("stale",))?.is_truthy()?
        || info.call_method1("get", ("stale",))?.is_truthy()?;
    result.set_item("stale", stale)?;
    for key in ["archive_as_of", "history_notice"] {
        if info.contains(key)? {
            result.set_item(key, info.get_item(key)?)?;
        }
    }
    Ok(())
}

// Register cleanup on the calling task's ExitStack. Cancellation can drop an
// in-flight Rust future without polling it again, so the task must unwind both
// ContextVars itself. Nested refreshes reuse the original revision.
#[pyfunction]
pub fn scoped_history<'py>(
    app: &Obj<'py>,
    stack: &Obj<'py>,
    arguments: &Bound<'py, PyDict>,
    function: &Obj<'py>,
    positional: &Bound<'py, pyo3::types::PyTuple>,
    keywords: &Bound<'py, PyDict>,
) -> PyResult<crate::scan_io::ScanRequest> {
    use pyo3::exceptions::{PyException, PyValueError};
    let py = app.py();
    let (symbol, period) = if let Some(key) = arguments.get_item("key")? {
        (key.get_item(0)?, key.get_item(1)?)
    } else {
        (
            arguments.as_any().get_item("symbol")?,
            arguments.call_method1("get", ("period",))?,
        )
    };
    let adjustment = arguments.call_method1("get", ("adjustment",))?;
    let prices = app.call_method1("chart_prices", (&symbol, adjustment))?;
    stack.call_method1("enter_context", (prices,))?;
    let revision = match app.call_method1("scope_for", (&symbol, &period)) {
        Err(e) if e.is_instance_of::<PyValueError>(py) => {
            let failure = http_error(py, 400, Some(&e.value(py).str()?.to_string()));
            failure.set_cause(py, Some(e));
            return Err(failure);
        }
        result => result?,
    };
    let scope = app.getattr("_scope")?;
    let reset = scope.getattr("reset")?;
    let token = scope.call_method1("set", (&revision,))?;
    stack.call_method1("callback", (reset, token))?;
    let pending = function.call(positional, Some(keywords))?.unbind();
    let app = app.clone().unbind();
    let (symbol, period, revision) = (symbol.unbind(), period.unbind(), revision.unbind());
    Ok(crate::scan_io::ScanRequest::new(move |io| async move {
        let result = io.wait(pending).await?;
        let archive = Python::with_gil(|py| -> PyResult<_> {
            let app = app.bind(py);
            let Some((provider, callback, code)) = history_metadata(
                &app.getattr("market_data")?,
                result.bind(py),
                symbol.bind(py),
                period.bind(py),
                revision.bind(py),
            )?
            else {
                return Ok(None);
            };
            let read = app
                .getattr("asyncio")?
                .call_method1("to_thread", (callback, code))?;
            Ok(Some((provider.unbind(), read.unbind())))
        })?;
        if let Some((provider, read)) = archive {
            let info = io.wait(read).await;
            Python::with_gil(|py| {
                let result = result.bind(py);
                let provider = provider.bind(py);
                match info.and_then(|value| history_freshness(result, provider, value.bind(py))) {
                    Err(e) if e.is_instance_of::<PyException>(py) => {
                        history_freshness(result, provider, py.None().bind(py))
                    }
                    outcome => outcome,
                }
            })?;
        }
        Ok(result)
    }))
}
