//! Logical chart subscriptions can share a single native OpenD kline channel.
use nas_market_opend::kline;
use pyo3::{
    exceptions::{PyKeyError, PyRuntimeError},
    prelude::*,
    types::{PyDict, PyList},
};
use std::collections::HashMap;

#[pyfunction]
pub fn opend_kline(symbol: &str, period: &str) -> PyResult<&'static str> {
    kline::channel(symbol, period).ok_or_else(|| PyKeyError::new_err(period.to_owned()))
}

#[pyfunction]
pub fn opend_periods(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let periods = PyDict::new(py);
    for (period, kind) in kline::PERIODS {
        periods.set_item(period, kind)?;
    }
    Ok(periods)
}

#[pyfunction]
pub fn period_from_push(value: &Bound<'_, PyAny>) -> PyResult<Option<&'static str>> {
    Ok(kline::push_period(&value.str()?.to_string()))
}

#[pyfunction]
pub fn subscription_key(key: &Bound<'_, PyAny>) -> PyResult<(String, &'static str)> {
    let symbol: String = key.get_item(0)?.extract()?;
    let kind = opend_kline(&symbol, &key.get_item(1)?.extract::<String>()?)?;
    Ok((symbol, kind))
}

#[pyfunction]
pub fn push_matches(key: &Bound<'_, PyAny>, symbol: &str, period: &str) -> PyResult<bool> {
    if !key.get_item(0)?.eq(symbol)? {
        return Ok(false);
    }
    Ok(opend_kline(symbol, &key.get_item(1)?.extract::<String>()?)? == opend_kline("", period)?)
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
    subscribe(active, sessions, key, maximum, clock, |kind| {
        open.call1((kind,)).map(drop)
    })
}

fn subscribe(
    active: &Bound<'_, PyDict>,
    sessions: &Bound<'_, PyDict>,
    key: &Bound<'_, PyAny>,
    maximum: i64,
    clock: &Bound<'_, PyAny>,
    open: impl FnOnce(&str) -> PyResult<()>,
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
        open(kind)?;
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
    release(
        active,
        sessions,
        listeners,
        clock,
        |symbol, kind| close.call1((symbol, kind))?.is_truthy(),
        |stamp| activity.call1((stamp,)).map(drop),
    )
}

fn release<'py>(
    active: &Bound<'py, PyDict>,
    sessions: &Bound<'py, PyDict>,
    listeners: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    close: impl Fn(&str, &str) -> PyResult<bool>,
    activity: impl Fn(Bound<'py, PyAny>) -> PyResult<()>,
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
            if !close(&channel.0, channel.1)? {
                break;
            }
            active.del_item(&key)?;
            if sessions.contains((&channel.0, channel.1))? {
                sessions.del_item((&channel.0, channel.1))?;
            }
            activity(clock.call0()?)?;
        } else {
            active.del_item(&key)?;
        }
    }
    Ok(())
}

type Obj<'py> = Bound<'py, PyAny>;

/// Intraday US streams can widen the session. Daily bars and other markets
/// always use the default session, including CN 240m backed by K_DAY.
pub(crate) fn session<'py>(sdk: &Obj<'py>, key: &Obj<'py>) -> PyResult<Obj<'py>> {
    let (symbol, period, mode): Key = key.extract()?;
    let name = if !symbol.starts_with("US.") || matches!(period.as_str(), "1d" | "1w" | "1mo") {
        "NONE"
    } else {
        match mode.as_str() {
            "regular" => "RTH",
            "extended" => "ETH",
            "all" => "ALL",
            _ => return Err(PyKeyError::new_err(mode)),
        }
    };
    sdk.getattr("Session")?.getattr(name)
}

pub(crate) fn subscribe_channel<'py>(
    bridge: &Obj<'py>,
    sdk: &Obj<'py>,
    key: &Obj<'py>,
    limit: i64,
    clock: &Obj<'py>,
) -> PyResult<()> {
    let py = bridge.py();
    let symbol = key.get_item(0)?;
    bridge.call_method1("check_permission", (&symbol,))?;
    let active = bridge.getattr("active")?;
    let sessions = bridge.getattr("live_sessions")?;
    let stamp = subscribe(
        active.downcast()?,
        sessions.downcast()?,
        key,
        limit,
        clock,
        |kind| {
            crate::opend_session::reset_on_failure(bridge, || {
                let ctx = bridge.call_method0("ensure")?;
                bridge.call_method0("rate_limit")?;
                let kwargs = PyDict::new(py);
                kwargs.set_item("session", session(sdk, key)?)?;
                kwargs.set_item("subscribe_push", true)?;
                let channels = PyList::new(py, [sdk.getattr("SubType")?.getattr(kind)?])?;
                let (ret, error): (Obj, Obj) = ctx
                    .call_method(
                        "subscribe",
                        (PyList::new(py, [&symbol])?, channels),
                        Some(&kwargs),
                    )?
                    .extract()?;
                if ret.ne(sdk.getattr("RET_OK")?)? {
                    bridge.call_method1("raise_quote_error", (&symbol, error))?;
                }
                Ok(())
            })
        },
    )?;
    if let Some(stamp) = stamp {
        bridge.setattr("last_activity", stamp)?;
    }
    Ok(())
}

pub(crate) fn release_channels<'py>(
    bridge: &Obj<'py>,
    sdk: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<()> {
    let py = bridge.py();
    release(
        bridge.getattr("active")?.downcast()?,
        bridge.getattr("live_sessions")?.downcast()?,
        &bridge.getattr("listeners")?,
        clock,
        |symbol, kind| {
            let close = || -> PyResult<()> {
                bridge.call_method0("rate_limit")?;
                let channels = PyList::new(py, [sdk.getattr("SubType")?.getattr(kind)?])?;
                let (ret, error): (Obj, Obj) = bridge
                    .getattr("ctx")?
                    .call_method1("unsubscribe", (vec![symbol], channels))?
                    .extract()?;
                if ret.ne(0)? {
                    return Err(PyRuntimeError::new_err(error.str()?.to_string()));
                }
                Ok(())
            };
            match close() {
                Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                    bridge.call_method1("reset", (e.value(py),))?;
                    Ok(false)
                }
                result => result.map(|_| true),
            }
        },
        |stamp| bridge.setattr("last_activity", stamp),
    )
}
