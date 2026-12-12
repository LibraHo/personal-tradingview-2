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
