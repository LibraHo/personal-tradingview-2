//! Read-only projections for the order-flow and option profile panels.
use crate::market_data::number;
use pyo3::{
    prelude::*,
    types::{PyDict, PyInt, PyList},
};
use std::collections::BTreeMap;

#[pyfunction]
pub fn ticker_rows<'py>(py: Python<'py>, rows: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyList>> {
    let ticks = PyList::empty(py);
    for incoming in rows.try_iter()? {
        let row = incoming?;
        let price = number(&row.get_item("price")?)?;
        let volume = number(&row.get_item("volume")?)?;
        if !price.is_finite() || !volume.is_finite() || price <= 0.0 || volume <= 0.0 {
            continue;
        }
        let raw = row.call_method1("get", ("turnover", price * volume))?;
        let turnover = if raw.is_none() {
            None
        } else {
            let v = number(&raw)?;
            v.is_finite().then_some(v)
        };
        let tick = PyDict::new(py);
        tick.set_item("sequence", row.get_item("sequence")?.str()?)?;
        tick.set_item("time", row.get_item("time")?.str()?)?;
        tick.set_item("price", price)?;
        tick.set_item("volume", volume)?;
        tick.set_item("direction", row.get_item("ticker_direction")?.str()?)?;
        tick.set_item("turnover", turnover)?;
        tick.set_item("type", row.call_method1("get", ("type", "UNKNOWN"))?.str()?)?;
        ticks.append(tick)?;
    }
    Ok(ticks)
}

#[derive(Default)]
struct Volume<'py> {
    call: Option<Bound<'py, PyAny>>,
    put: Option<Bound<'py, PyAny>>,
}

#[pyfunction]
pub fn option_volumes<'py>(
    py: Python<'py>,
    chain: &Bound<'py, PyAny>,
    fetch: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    project_volumes(py, chain, |codes| fetch.call1((codes,)))
}

pub(crate) fn project_volumes<'py>(
    py: Python<'py>,
    chain: &Bound<'py, PyAny>,
    fetch: impl Fn(Bound<'py, PyList>) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    // All accepted strikes are positive finite doubles, so their unsigned
    // IEEE representation has the same order as their numeric value.
    let mut strikes: BTreeMap<u64, Volume<'py>> = BTreeMap::new();
    let contracts = PyDict::new(py);
    for incoming in chain.try_iter()? {
        let row = incoming?;
        let strike = number(&row.get_item("strike_price")?)?;
        let side = row.get_item("option_type")?.str()?.call_method0("lower")?;
        if !strike.is_finite() || strike <= 0.0 {
            continue;
        }
        let call = side.eq("call")?;
        if !call && !side.eq("put")? {
            continue;
        }
        let key = strike.to_bits();
        contracts.set_item(row.get_item("code")?, (key, call))?;
        strikes.entry(key).or_default();
    }
    let codes = contracts.keys();
    for start in (0..codes.len()).step_by(400) {
        let batch = fetch(codes.get_slice(start, (start + 400).min(codes.len())))?;
        for incoming in batch.try_iter()? {
            let row = incoming?;
            let contract = contracts.get_item(row.get_item("code")?)?;
            let volume = row.call_method1("get", ("volume",))?;
            let Some(contract) = contract else {
                continue;
            };
            if volume.is_none() || !volume.extract::<f64>()?.is_finite() || volume.lt(0)? {
                continue;
            }
            let (key, call) = contract.extract::<(u64, bool)>()?;
            let strike = strikes.get_mut(&key).expect("contract has a strike");
            let sum = if call {
                &mut strike.call
            } else {
                &mut strike.put
            };
            let count = py.get_type::<PyInt>().call1((volume,))?;
            *sum = Some(match sum.take() {
                Some(previous) => previous.add(count)?,
                None => count,
            });
        }
    }
    let rows = PyList::empty(py);
    for (key, volume) in strikes {
        let row = PyDict::new(py);
        row.set_item("strike", f64::from_bits(key))?;
        row.set_item("call", volume.call)?;
        row.set_item("put", volume.put)?;
        rows.append(row)?;
    }
    Ok(rows)
}
