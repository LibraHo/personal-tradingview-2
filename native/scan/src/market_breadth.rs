//! Read the same confirmed daily rows as the chart provider. Aggregates that
//! depend on the runtime's numeric tower use its sum/ordering primitives.
use pyo3::{
    exceptions::{PyIndexError, PyValueError},
    prelude::*,
    types::{PyDict, PyList},
};
use std::collections::VecDeque;

#[pyfunction]
pub fn breadth_sample<'py>(
    py: Python<'py>,
    symbol: &Bound<'py, PyAny>,
    history: &Bound<'py, PyAny>,
    proxy: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyDict>> {
    let mut bars = VecDeque::new();
    let window = if proxy.is_some() { 2 } else { 253 };
    for row in history.try_iter()? {
        let row = row?;
        if row.get_item("confirmed")?.is_truthy()? {
            if bars.len() == window {
                bars.pop_front();
            }
            bars.push_back(row);
        }
    }
    if proxy.is_none() && bars.len() < 51 {
        return Err(PyValueError::new_err("MA50 与涨跌需要至少51根完整日线"));
    }
    let missing = || PyIndexError::new_err("list index out of range");
    let last = bars.back().ok_or_else(missing)?;
    let close = last.get_item("close")?;
    let prev = bars
        .get(bars.len().wrapping_sub(2))
        .ok_or_else(missing)?
        .get_item("close")?;
    let result = PyDict::new(py);
    result.set_item("symbol", symbol)?;
    if let Some(name) = proxy {
        result.set_item("name", name)?;
    } else {
        result.set_item("time", last.get_item("time")?)?;
    }
    result.set_item("change", close.div(prev)?.sub(1)?.mul(100)?)?;
    if proxy.is_some() {
        result.set_item("time", last.get_item("time")?)?;
        result.set_item("instrument", "ETF proxy")?;
        return Ok(result);
    }
    let sum = py.import("builtins")?.getattr("sum")?;
    for (field, period) in [("ma20", 20), ("ma50", 50)] {
        let prices = PyList::empty(py);
        for row in bars.iter().skip(bars.len() - period) {
            prices.append(row.get_item("close")?)?;
        }
        result.set_item(field, close.gt(sum.call1((prices,))?.div(period)?)?)?;
    }
    if bars.len() == 253 {
        let prices = PyList::empty(py);
        for row in bars.iter().take(252) {
            prices.append(row.get_item("close")?)?;
        }
        let builtins = py.import("builtins")?;
        result.set_item(
            "new_high",
            close.gt(builtins.call_method1("max", (&prices,))?)?,
        )?;
        result.set_item(
            "new_low",
            close.lt(builtins.call_method1("min", (&prices,))?)?,
        )?;
    } else {
        result.set_item("new_high", py.None())?;
        result.set_item("new_low", py.None())?;
    }
    Ok(result)
}

fn ratio(value: usize, total: usize) -> Option<f64> {
    (total > 0).then(|| value as f64 / total as f64)
}

#[pyfunction]
pub fn breadth_totals<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyList>,
    proxies: &Bound<'py, PyList>,
    expected: usize,
) -> PyResult<Bound<'py, PyDict>> {
    let (mut up, mut down, mut flat, mut ma20, mut ma50, mut long, mut high, mut low) =
        (0, 0, 0, 0, 0, 0, 0, 0);
    for row in rows {
        let change = row.get_item("change")?;
        up += usize::from(change.gt(0)?);
        down += usize::from(change.lt(0)?);
        flat += usize::from(change.eq(0)?);
        ma20 += usize::from(row.get_item("ma20")?.is_truthy()?);
        ma50 += usize::from(row.get_item("ma50")?.is_truthy()?);
        let h = row.get_item("new_high")?;
        if !h.is_none() {
            long += 1;
            high += usize::from(h.is_truthy()?);
            low += usize::from(row.get_item("new_low")?.is_truthy()?);
        }
    }
    let n = rows.len();
    let result = PyDict::new(py);
    for (k, v) in [
        ("expected", expected),
        ("denominator", n),
        ("up", up),
        ("down", down),
        ("flat", flat),
        ("high_low_denominator", long),
        ("new_high", high),
        ("new_low", low),
    ] {
        result.set_item(k, v)?;
    }
    for (k, v) in [
        ("coverage", ratio(n, expected)),
        ("up_ratio", ratio(up, n)),
        ("above_ma20_ratio", ratio(ma20, n)),
        ("above_ma50_ratio", ratio(ma50, n)),
    ] {
        result.set_item(k, v)?;
    }
    let mut advancing = 0_usize;
    let mut observed = 0_usize;
    for row in proxies.iter().take(11) {
        if row.contains("change")? {
            observed += 1;
            advancing += usize::from(row.get_item("change")?.gt(0)?);
        }
    }
    let diffusion = PyDict::new(py);
    diffusion.set_item("up", advancing)?;
    diffusion.set_item("denominator", observed)?;
    diffusion.set_item("definition", "11行业ETF中当日上涨的ETF比例，不代表个股宽度")?;
    result.set_item("industry_diffusion", diffusion)?;
    Ok(result)
}
