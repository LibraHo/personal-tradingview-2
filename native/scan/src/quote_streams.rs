//! Vendor calls are made under the caller's reentrant subscription lock.
use crate::market_routes::{attr, market_of};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PySet},
};

#[pyfunction]
pub fn subscribe_provider(
    manager: &Bound<'_, PyAny>,
    key: &Bound<'_, PyAny>,
    clock: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let market = manager.getattr("market")?;
    if !market.getattr("live")?.is_truthy()? {
        return Err(PyValueError::new_err("当前行情源与复权口径只支持历史刷新"));
    }
    let active = manager.getattr("active")?.downcast_into::<PyDict>()?;
    if let Some(entry) = active.get_item(key)? {
        if let Some(check) =
            attr(&market.getattr("provider")?, "is_subscribed")?.filter(|v| !v.is_none())
        {
            if check.call1((key,))?.is_truthy()? {
                return Ok(());
            }
        } else {
            return Ok(());
        }
        active.del_item(key)?;
        entry.get_item(0)?.call0()?;
    }
    if manager.getattr("limit")?.le(active.len())? {
        return Err(PyValueError::new_err("实时订阅已达到上限"));
    }
    let basis = market.getattr("adjustment")?;
    let subscribe = market.call_method1("feature", ("subscribe_bars",))?;
    // Capture the basis at subscribe time. SDK callbacks run outside the
    // originating request context and may arrive synchronously during setup.
    let py = manager.py();
    let emit = py.import("functools")?.call_method1(
        "partial",
        (
            wrap_pyfunction!(emit_quotes, py)?,
            manager.getattr("publish")?,
            key,
            &basis,
        ),
    )?;
    let cancel = subscribe.call1((key, basis, emit))?;
    active.set_item(key, (cancel, clock.call0()?))?;
    Ok(())
}

#[pyfunction]
pub fn release_provider(
    manager: &Bound<'_, PyAny>,
    clock: &Bound<'_, PyAny>,
    close: bool,
) -> PyResult<()> {
    let active = manager.getattr("active")?.downcast_into::<PyDict>()?;
    for item in active.items() {
        let key = item.get_item(0)?;
        let entry = item.get_item(1)?;
        if !close {
            if manager
                .getattr("listeners")?
                .call_method1("get", (&key,))?
                .is_truthy()?
            {
                continue;
            }
            let age: f64 =
                clock.call0()?.extract::<f64>()? - entry.get_item(1)?.extract::<f64>()?;
            if !(age >= 65.) {
                continue;
            }
        }
        entry.get_item(0)?.call0()?;
        active.del_item(key)?;
    }
    Ok(())
}

#[pyfunction]
pub fn routed_active<'py>(
    py: Python<'py>,
    managers: &Bound<'py, PyDict>,
) -> PyResult<Bound<'py, PySet>> {
    let set = PySet::empty(py)?;
    for (_, manager) in managers {
        for key in manager.getattr("active")?.try_iter()? {
            set.add(key?)?;
        }
    }
    Ok(set)
}

#[pyfunction]
pub fn routed_connected<'py>(
    py: Python<'py>,
    managers: &Bound<'py, PyDict>,
    key: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let manager = managers.as_any().get_item(market_of(&key.get_item(0)?)?)?;
    let healthy = attr(
        &manager.getattr("market")?.getattr("provider")?,
        "stream_healthy",
    )?;
    let subscribed = manager.getattr("active")?.contains(key)?;
    if subscribed {
        if let Some(healthy) = healthy.filter(|v| !v.is_none()) {
            return healthy.call1((key,));
        }
    }
    Ok(subscribed.into_pyobject(py)?.to_owned().into_any())
}

#[pyfunction]
pub fn routed_subscribe(streams: &Bound<'_, PyAny>, key: &Bound<'_, PyAny>) -> PyResult<()> {
    let symbol = key.get_item(0)?;
    let metadata = streams
        .getattr("routes")?
        .call_method1("metadata", (&symbol, key.get_item(1)?))?;
    if !metadata.get_item("live_supported")?.is_truthy()? {
        return Err(PyValueError::new_err(
            metadata.get_item("live_reason")?.extract::<String>()?,
        ));
    }
    let active = streams.getattr("active")?;
    if !active.contains(key)? && streams.getattr("limit")?.le(active.len()?)? {
        return Err(PyValueError::new_err("实时订阅已达到上限"));
    }
    streams
        .getattr("managers")?
        .get_item(market_of(&symbol)?)?
        .call_method1("subscribe", (key,))?;
    Ok(())
}

#[pyfunction]
fn emit_quotes<'py>(
    publish: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    basis: &Bound<'py, PyAny>,
    rows: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = publish.py();
    let bars = crate::market_data::quote_bars(
        py,
        rows,
        key,
        basis,
        &py.None().into_bound(py),
        None,
        None,
        true,
    )?;
    publish.call1((key, bars))
}
