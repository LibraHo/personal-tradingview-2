//! Logical chart subscriptions can share a single native OpenD kline channel.
use pyo3::{
    exceptions::{PyKeyError, PyRuntimeError},
    prelude::*,
    types::PyDict,
};
use std::collections::HashMap;

#[pyfunction]
pub fn opend_kline(symbol: &str, period: &str) -> PyResult<&'static str> {
    Ok(match period {
        "1m" => "K_1M",
        "5m" => "K_5M",
        "15m" => "K_15M",
        "30m" => "K_30M",
        "60m" => "K_60M",
        "120m" | "240m" if symbol.starts_with("US.") => "K_60M",
        "240m" if symbol.starts_with("SH.") || symbol.starts_with("SZ.") => "K_DAY",
        "120m" => "K_120M",
        "240m" => "K_240M",
        "1d" => "K_DAY",
        "1w" => "K_WEEK",
        "1mo" => "K_MON",
        _ => return Err(PyKeyError::new_err(period.to_owned())),
    })
}

type Key = (String, String, String);

fn session_rank(session: &str) -> PyResult<u8> {
    match session {
        "regular" => Ok(0),
        "extended" => Ok(1),
        "all" => Ok(2),
        _ => Err(PyKeyError::new_err(session.to_owned())),
    }
}

#[pyfunction]
pub fn opend_subscribe(
    active: &Bound<'_, PyDict>,
    sessions: &Bound<'_, PyDict>,
    key: &Bound<'_, PyAny>,
    maximum: i64,
    clock: &Bound<'_, PyAny>,
    open: &Bound<'_, PyAny>,
) -> PyResult<Option<f64>> {
    if active.contains(key)? {
        return Ok(None);
    }
    if active.len() as i64 >= maximum {
        return Err(PyRuntimeError::new_err("实时订阅已达到本服务配置的上限"));
    }
    let (symbol, period, session): Key = key.extract()?;
    let kind = opend_kline(&symbol, &period)?;
    let channel = (symbol.as_str(), kind);
    let reuse = match sessions.get_item(channel)? {
        Some(prior) if !prior.is_none() => {
            session_rank(&prior.extract::<String>()?)? >= session_rank(&session)?
        }
        _ => false,
    };
    if !reuse {
        open.call1((kind,))?;
    }
    active.set_item(key, clock.call0()?)?;
    if !reuse {
        sessions.set_item(channel, session)?;
    }
    Ok(Some(clock.call0()?.extract()?))
}

#[pyfunction]
pub fn opend_release(
    active: &Bound<'_, PyDict>,
    sessions: &Bound<'_, PyDict>,
    listeners: &Bound<'_, PyAny>,
    clock: &Bound<'_, PyAny>,
    close: &Bound<'_, PyAny>,
    activity: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let mut counts = HashMap::new();
    let mut entries = Vec::with_capacity(active.len());
    for (key, stamp) in active.iter() {
        let (symbol, period, _): Key = key.extract()?;
        let channel = (symbol.clone(), opend_kline(&symbol, &period)?);
        *counts.entry(channel.clone()).or_insert(0usize) += 1;
        entries.push((key, stamp, channel));
    }
    for (key, stamp, channel) in entries {
        if listeners.call_method1("get", (&key,))?.is_truthy()?
            || clock.call0()?.extract::<f64>()? - stamp.extract::<f64>()? < 65.
        {
            continue;
        }
        let remaining = counts.get_mut(&channel).unwrap();
        *remaining -= 1;
        if *remaining == 0 {
            // The adapter resets the connection on SDK failure, which clears both maps.
            if !close.call1((&channel.0, channel.1))?.is_truthy()? {
                break;
            }
            active.del_item(&key)?;
            if sessions.contains((&channel.0, channel.1))? {
                sessions.del_item((&channel.0, channel.1))?;
            }
            activity.call1((clock.call0()?,))?;
        } else {
            active.del_item(&key)?;
        }
    }
    Ok(())
}
