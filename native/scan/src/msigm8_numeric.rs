//! Mai MACD turns using original numeric operands when f64 vectorization is unsuitable.
use crate::basic_indicators::pair;
use crate::extra_numeric::{column, map};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList},
    IntoPyObjectExt,
};

type Obj<'py> = Bound<'py, PyAny>;

struct Turn<'py> {
    at: i64,
    level: Obj<'py>,
    peak: Obj<'py>,
    expanded: i64,
    triggered: i64,
}
impl<'py> Turn<'py> {
    fn new(py: Python<'py>) -> Self {
        Self {
            at: -1,
            level: py.None().into_bound(py),
            peak: py.None().into_bound(py),
            expanded: -1,
            triggered: -1,
        }
    }
}

#[pyfunction]
pub fn msigm8_histogram<'py>(
    bars: &Obj<'py>,
    histogram: &Obj<'py>,
    valid_bars: &Obj<'py>,
    buffer_rate: &Obj<'py>,
    fast: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = bars.py();
    if !fast.is_none()
        && bars.is_exact_instance_of::<PyList>()
        && histogram.is_exact_instance_of::<PyList>()
        && valid_bars.is_exact_instance_of::<PyInt>()
        && valid_bars.gt(0)?
        && valid_bars.le(2000)?
        && (buffer_rate.is_exact_instance_of::<PyFloat>()
            || buffer_rate.is_exact_instance_of::<PyInt>())
        && buffer_rate.ge(0)?
        && buffer_rate.le(1)?
    {
        let result = fast.call1((bars, 1, 1, 1, valid_bars, buffer_rate, histogram))?;
        if !result.is_none() {
            return Ok(result.downcast_into()?);
        }
    }
    let out = PyDict::new(py);
    let mut state = [Turn::new(py), Turn::new(py)];
    // Retain API field order, including BUY ahead of SELL for the two unfiltered triggers.
    for field in ["TURN", "LEVEL", "AGE", "SIGNAL", "START", "MARKER"] {
        for side in ["SELL", "BUY"] {
            out.set_item(format!("{side}_{field}"), PyList::empty(py))?;
        }
    }
    for side in ["BUY", "SELL"] {
        out.set_item(side, PyList::empty(py))?;
    }
    for (i, b) in bars.try_iter()?.enumerate() {
        let b = b?;
        let clock = i as i64;
        for (idx, side) in ["SELL", "BUY"].into_iter().enumerate() {
            let s = &mut state[idx];
            let sell = idx == 0;
            let above = |a: &Obj<'py>, b: &Obj<'py>| if sell { a.gt(b) } else { a.lt(b) };
            let pivot = if i >= 2 {
                let before = histogram.get_item(i - 2)?;
                let middle = histogram.get_item(i - 1)?;
                (if sell {
                    before.lt(&middle)?
                } else {
                    before.gt(&middle)?
                }) && above(&middle, &histogram.get_item(i)?)?
            } else {
                false
            };
            if pivot {
                s.at = clock;
                s.level = bars
                    .get_item(i - 1)?
                    .get_item(if sell { "low" } else { "high" })?;
                s.peak = histogram.get_item(i - 1)?;
            }
            let age = (s.at >= 0).then_some(clock - s.at);
            if !s.peak.is_none() && above(&histogram.get_item(i)?, &s.peak)? {
                s.expanded = clock;
            }
            let close = b.get_item("close")?;
            let gap = close.mul(buffer_rate)?;
            let trigger = if s.level.is_none() {
                false
            } else if sell {
                close.lt(s.level.sub(gap)?)? || (pivot && close.lt(&s.level)?)
            } else {
                close.gt(s.level.add(gap)?)? || (pivot && close.gt(&s.level)?)
            };
            let signal = trigger
                && (clock - s.at + 1).into_bound_py_any(py)?.le(valid_bars)?
                && s.at > s.expanded
                && s.triggered < s.at;
            let append = |field: &str, value: Obj<'py>| -> PyResult<()> {
                let key = if field.is_empty() {
                    side.to_string()
                } else {
                    format!("{side}_{field}")
                };
                out.as_any()
                    .get_item(key)?
                    .downcast::<PyList>()?
                    .append(value)
            };
            append("TURN", i32::from(pivot).into_bound_py_any(py)?)?;
            append("LEVEL", s.level.clone())?;
            append("AGE", age.into_bound_py_any(py)?)?;
            append("SIGNAL", i32::from(signal).into_bound_py_any(py)?)?;
            append("START", signal.then_some(s.at - 1).into_bound_py_any(py)?)?;
            let pad = b.get_item("high")?.sub(b.get_item("low")?)?.mul(0.25)?;
            let marker = if !signal {
                py.None().into_bound(py)
            } else if sell {
                b.get_item("high")?.add(pad)?
            } else {
                b.get_item("low")?.sub(pad)?
            };
            append("MARKER", marker)?;
            append("", i32::from(trigger).into_bound_py_any(py)?)?;
            if trigger {
                s.triggered = clock;
            }
        }
    }
    Ok(out)
}

#[pyfunction]
pub fn msigm8_series<'py>(
    bars: &Obj<'py>,
    p: &Obj<'py>,
    fast: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    if !fast.is_none() && bars.is_exact_instance_of::<PyList>() {
        let result = fast.call1((
            bars,
            p.get_item("fast")?,
            p.get_item("slow")?,
            p.get_item("signal")?,
            p.get_item("validBars")?,
            p.get_item("bufferRate")?,
        ))?;
        if !result.is_none() {
            return Ok(result.downcast_into()?);
        }
    }
    let py = bars.py();
    let ema = |values: &Obj<'py>, period: Obj<'py>| {
        let mut last = py.None().into_bound(py);
        map(values, |_, v| {
            last = if last.is_none() {
                v
            } else {
                last.add(v.sub(&last)?.mul(2)?.div(period.add(1)?)?)?
            };
            Ok(last.clone())
        })
    };
    let close = column(bars, "close")?;
    let a = ema(&close, p.get_item("fast")?)?;
    let b = ema(&close, p.get_item("slow")?)?;
    let dif = pair(&a, &b, |x, y| x.sub(y))?;
    let dea = ema(&dif, p.get_item("signal")?)?;
    let hist = pair(&dif, &dea, |x, y| x.sub(y)?.mul(2))?;
    let signals = msigm8_histogram(
        bars,
        &hist,
        &p.get_item("validBars")?,
        &p.get_item("bufferRate")?,
        fast,
    )?;
    let out = PyDict::new(py);
    out.set_item("DIF", dif)?;
    out.set_item("DEA", dea)?;
    out.set_item("MACDH", hist)?;
    out.update(signals.as_mapping())?;
    Ok(out)
}
