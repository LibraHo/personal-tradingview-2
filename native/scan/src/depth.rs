//! OpenD order-book normalization and per-feed quota. The SDK owns the actual subscription.
use crate::market_data::number;
use pyo3::{
    exceptions::{PyIndexError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyFloat, PyList, PySlice},
};
use std::collections::HashMap;

#[pyfunction]
pub fn depth_levels<'py>(
    py: Python<'py>,
    book: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let result = PyList::empty(py);
    for (key, side) in [("Bid", "buy"), ("Ask", "sell")] {
        let side_rows = book
            .call_method1("get", (key, PyList::empty(py)))?
            .get_item(py.get_type::<PySlice>().call1((py.None(), 60))?)?;
        let mut indices = HashMap::new();
        let mut grouped: Vec<(f64, f64)> = Vec::new();
        for raw in side_rows.try_iter()? {
            let row = raw?;
            let values = (|| -> PyResult<(f64, f64)> {
                Ok((number(&row.get_item(0)?)?, number(&row.get_item(1)?)?))
            })();
            let (price, qty) = match values {
                Ok((p, q)) if p.is_finite() && q.is_finite() && p > 0. && q > 0. => (p, q),
                Ok(_) => continue,
                Err(e)
                    if e.is_instance_of::<PyTypeError>(py)
                        || e.is_instance_of::<PyValueError>(py)
                        || e.is_instance_of::<PyIndexError>(py) =>
                {
                    continue
                }
                Err(e) => return Err(e),
            };
            let i = *indices.entry(price.to_bits()).or_insert_with(|| {
                grouped.push((price, 0.));
                grouped.len() - 1
            });
            grouped[i].1 += qty;
        }
        for (price, qty) in grouped {
            let row = PyDict::new(py);
            row.set_item("side", side)?;
            row.set_item("price", price)?;
            row.set_item("qty", qty)?;
            row.set_item(
                "amount",
                PyFloat::new(py, price * qty).call_method1("__round__", (2,))?,
            )?;
            result.append(row)?;
        }
    }
    Ok(result)
}

#[pyfunction]
pub fn depth_subscribe(
    py: Python<'_>,
    subscriptions: &Bound<'_, PyDict>,
    symbol: &str,
    now: f64,
    subscribe: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if let Some(entry) = subscriptions.get_item(symbol)? {
        entry.set_item(1, now)?;
    } else {
        if subscriptions.len() >= 4 {
            return Err(PyValueError::new_err(
                "最多同时订阅四只股票，关闭其他面板后约一分钟释放额度",
            ));
        }
        subscribe.call0()?;
        subscriptions.set_item(symbol, PyList::new(py, [now, now])?)?;
    }
    Ok(())
}

#[pyfunction]
pub fn depth_idle(subscriptions: &Bound<'_, PyDict>, now: f64) -> PyResult<Vec<Py<PyAny>>> {
    let mut idle = Vec::new();
    for (symbol, pair) in subscriptions.iter() {
        let [start, used]: [f64; 2] = pair.extract()?;
        if now - start >= 65. && now - used >= 65. {
            idle.push(symbol.unbind());
        }
    }
    Ok(idle)
}

#[pyfunction]
pub fn depth_ticks<'py>(
    cache: &Bound<'py, PyDict>,
    symbol: &str,
    now: f64,
    fetch: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    if let Some(entry) = cache.get_item(symbol)? {
        let stamp = entry.get_item(0)?.extract::<f64>()?;
        if !(now - stamp >= 0.8) {
            return entry.get_item(1);
        }
    }
    let result = fetch.call0()?;
    cache.set_item(symbol, (now, &result))?;
    Ok(result)
}

#[pyfunction]
pub fn depth_snapshot<'py>(
    cache: &Bound<'py, PyDict>,
    states: &Bound<'py, PyDict>,
    symbol: &str,
    now: f64,
    fetch: &Bound<'py, PyAny>,
    fetch_state: &Bound<'py, PyAny>,
    project: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    if let Some(entry) = cache.get_item(symbol)? {
        if now - entry.get_item(0)?.extract::<f64>()? < 2.0 {
            return entry.get_item(1);
        }
    }
    let load = || {
        let book = fetch.call0()?;
        let (stamp, mut state) = if let Some(entry) = states.get_item(symbol)? {
            (entry.get_item(0)?.extract::<f64>()?, entry.get_item(1)?)
        } else {
            (
                0.,
                pyo3::types::PyString::new(cache.py(), "UNKNOWN").into_any(),
            )
        };
        if now - stamp > 10.0 {
            state = fetch_state.call0()?;
            states.set_item(symbol, (now, &state))?;
        }
        let result = project.call1((book, state))?;
        cache.set_item(symbol, (now, &result))?;
        Ok(result)
    };
    let result: PyResult<_> = load();
    if result
        .as_ref()
        .is_err_and(|e| e.is_instance_of::<pyo3::exceptions::PyException>(cache.py()))
    {
        if cache.contains(symbol)? {
            cache.del_item(symbol)?;
        }
    }
    result
}
