//! Resolve the defense price from the last eligible reference bar. Only cache
//! indicator vectors for a complete series; other rules see a closed prefix.
use crate::order_preview::get;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySlice},
};

type Obj<'py> = Bound<'py, PyAny>;

pub(super) fn section<'py>(record: &Obj<'py>, key: &str) -> PyResult<Obj<'py>> {
    let value = get(record, key)?;
    Ok(if value.is_truthy()? {
        value
    } else {
        PyDict::new(record.py()).into_any()
    })
}

fn normalized<'py>(price: Obj<'py>) -> PyResult<Obj<'py>> {
    let py = price.py();
    if !price.is_none() && price.extract::<f64>()?.is_finite() && price.gt(0)? {
        py.import("builtins")?.call_method1("round", (price, 8))
    } else {
        Ok(py.None().into_bound(py))
    }
}

fn is_indicator(condition: &Obj<'_>) -> PyResult<bool> {
    if !condition.is_truthy()? {
        return Ok(false);
    }
    let source = condition.get_item("source")?;
    for name in ["SMA", "EMA", "BOLL", "VWAP", "BBI"] {
        if source.eq(name)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn values<'py>(
    bars: &Obj<'py>,
    condition: &Obj<'py>,
    calculate: &Obj<'py>,
    default: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let params = condition.get_item("params")?;
    let kwargs = PyDict::new(bars.py());
    kwargs.set_item("reset", params.call_method1("get", ("reset", "session"))?)?;
    let lines = calculate.call((bars, condition.get_item("source")?, params), Some(&kwargs))?;
    lines.call_method1("get", (condition.get_item("line")?, default))
}

#[pyfunction]
pub fn plan_defense<'py>(
    plan: &Obj<'py>,
    bars: &Obj<'py>,
    calculate: &Obj<'py>,
    six_boundary: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = bars.py();
    let risk = section(&section(plan, "details")?, "risk")?;
    let rule = get(&risk, "defense_reference")?;
    if !rule.is_truthy()? {
        return get(plan, "stop");
    }
    if !bars.is_truthy()? {
        return Ok(py.None().into_bound(py));
    }
    let condition = get(&rule, "condition")?;
    let price = if condition.is_truthy()? && condition.get_item("source")?.eq("SIXPULSE")? {
        six_boundary.call1((bars, condition))?
    } else if is_indicator(&condition)? {
        let default = PyList::new(py, [py.None()])?;
        values(bars, &condition, calculate, &default)?.get_item(-1)?
    } else if rule.get_item("label")?.eq("前 20 根低点")? && bars.len()? >= 21 {
        let window = bars.get_item(PySlice::new(py, -21, -1, 1))?;
        let mut lowest: Option<Obj<'py>> = None;
        for bar in window.try_iter()? {
            let low = bar?.get_item("low")?;
            if match &lowest {
                None => true,
                Some(current) => low.lt(current)?,
            } {
                lowest = Some(low);
            }
        }
        lowest.unwrap_or_else(|| py.None().into_bound(py))
    } else if rule.get_item("label")?.eq("入场参考 − 2×ATR14")? && bars.len()? >= 14 {
        let params = PyDict::new(py);
        params.set_item("period", 14)?;
        let atr = calculate
            .call1((bars, "ATR", params))?
            .get_item("main")?
            .get_item(-1)?;
        let mut entry = get(&risk, "entry_price")?;
        if !entry.is_truthy()? {
            entry = bars.get_item(-1)?.get_item("close")?;
        }
        entry.sub(2i32.into_pyobject(py)?.as_any().mul(atr)?)?
    } else {
        return Ok(py.None().into_bound(py));
    };
    normalized(price)
}

fn through(ends: &Obj<'_>, stamp: &Obj<'_>) -> PyResult<usize> {
    let (mut lo, mut hi) = (0, ends.len()?);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if stamp.lt(ends.get_item(mid)?)? {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    Ok(lo)
}

#[pyfunction]
pub fn plan_series_level<'py>(
    series: &Obj<'py>,
    version: &Obj<'py>,
    stamp: &Obj<'py>,
    dump: &Obj<'py>,
    calculate: &Obj<'py>,
    defense: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = series.py();
    let count = through(&series.getattr("ends")?, stamp)?;
    let grid = series.getattr("grid_ends")?;
    let expected = through(&grid, stamp)?;
    if count == 0
        || expected == 0
        || !series
            .getattr("by_end")?
            .contains(grid.get_item(expected - 1)?)?
    {
        return Ok(py.None().into_bound(py));
    }
    let bars = series.getattr("bars")?;
    let rule = version
        .get_item("details")?
        .get_item("risk")?
        .get_item("defense_reference")?;
    let condition = get(&rule, "condition")?;
    if is_indicator(&condition)? {
        let key = (
            condition.get_item("source")?,
            dump.call1((condition.get_item("params")?,))?,
            condition.get_item("line")?,
        )
            .into_pyobject(py)?;
        let cache = series.getattr("indicators")?;
        if !cache.contains(&key)? {
            cache.set_item(
                &key,
                values(&bars, &condition, calculate, &PyList::empty(py))?,
            )?;
        }
        let line = cache.get_item(key)?;
        return if count <= line.len()? {
            normalized(line.get_item(count - 1)?)
        } else {
            Ok(py.None().into_bound(py))
        };
    }
    let key = (
        version.get_item("id")?,
        version.get_item("revision")?,
        count,
    )
        .into_pyobject(py)?;
    let cache = series.getattr("cache")?;
    if !cache.contains(&key)? {
        let prefix = bars.get_item(PySlice::new(py, 0, count as isize, 1))?;
        cache.set_item(&key, defense.call1((version, prefix))?)?;
    }
    cache.get_item(key)
}
