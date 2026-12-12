//! Advanced-indicator parameters, recursive averages and signal counters. Preserve the
//! arithmetic of non-vector inputs (including integers, Decimal and missing observations).
use crate::extra_numeric::map;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList},
    IntoPyObjectExt,
};

type Obj<'py> = Bound<'py, PyAny>;
type List<'py> = Bound<'py, PyList>;

#[pyfunction]
pub fn advanced_parameters<'py>(
    name: &Obj<'py>,
    inputs: &Obj<'py>,
    defaults: &Bound<'py, PyDict>,
    signal_settings: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = name.py();
    let Some(fields) = defaults.get_item(name)? else {
        return Ok(py.None().into_bound(py));
    };
    if !inputs.is_instance_of::<PyDict>() {
        return Err(PyValueError::new_err("指标参数须为对象"));
    }
    let out = PyDict::new(py);
    let sar = name.eq("SAR")?;
    for (key, default) in fields.downcast::<PyDict>()?.iter() {
        let label = key.extract::<String>()?;
        let fractional = matches!(
            label.as_str(),
            "multiplier" | "stddev" | "start" | "increment" | "maximum" | "bufferRate"
        );
        let buffer = label == "bufferRate";
        let limit = if sar || buffer {
            1
        } else if fractional {
            100
        } else {
            2000
        };
        let v = inputs.call_method1("get", (&key, default))?;
        let numeric = v.is_instance_of::<PyInt>() || v.is_instance_of::<PyFloat>();
        let in_range = numeric && (if buffer { v.ge(0)? } else { v.gt(0)? }) && v.le(limit)?;
        if !numeric || v.is_instance_of::<PyBool>() || !v.extract::<f64>()?.is_finite() || !in_range
        {
            return Err(PyValueError::new_err(format!(
                "{label} 参数无效（须为正数，最大 {limit}）"
            )));
        }
        let value = if fractional {
            v
        } else {
            let integer = py.get_type::<PyInt>().call1((&v,))?;
            if integer.ne(v)? {
                return Err(PyValueError::new_err(format!(
                    "{label} 参数无效（须为正数，最大 {limit}）"
                )));
            }
            integer
        };
        out.set_item(key, value)?;
    }
    let v = |key| out.as_any().get_item(key);
    if out.contains("fast")? && v("fast")?.ge(v("slow")?)? {
        return Err(PyValueError::new_err("慢线周期须大于快线周期"));
    }
    if (name.eq("SIXPULSE")? || name.eq("SIXPULSE_SIGNAL")?)
        && (v("rsiFast")?.ge(v("rsiSlow")?)? || v("mtmFast")?.ge(v("mtmSlow")?)?)
    {
        return Err(PyValueError::new_err("RSI、MTM 慢线周期须大于快线周期"));
    }
    if sar && (v("start")?.gt(v("maximum")?)? || v("increment")?.gt(v("maximum")?)?) {
        return Err(PyValueError::new_err("初始加速和步长不得大于最大加速"));
    }
    if name.eq("SIXPULSE_SIGNAL")? {
        signal_settings.call1((inputs,))?;
    }
    Ok(out.into_any())
}

#[pyfunction]
pub fn advanced_average<'py>(
    values: &Obj<'py>,
    n: &Obj<'py>,
    operation: &str,
    smooth: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let fast = smooth.call1((values, n, operation))?;
    if !fast.is_none() {
        return Ok(fast);
    }
    let py = values.py();
    let zero = 0.into_bound_py_any(py)?;
    let mut last = py.None().into_bound(py);
    let mut total = zero.clone();
    let mut count = 0usize;
    let exponential = operation == "delta";
    Ok(map(values, |_, v| {
        if v.is_none() {
            if !exponential {
                last = py.None().into_bound(py);
                total = zero.clone();
                count = 0;
            }
            return Ok(v);
        }
        last = if exponential {
            if last.is_none() {
                v
            } else {
                last.add(v.sub(&last)?.mul(2)?.div(n.add(1)?)?)?
            }
        } else if last.is_none() {
            total = total.add(v)?;
            count += 1;
            if n.gt(count)? {
                return Ok(py.None().into_bound(py));
            }
            total.div(n)?
        } else {
            last.add(v.sub(&last)?.div(n)?)?
        };
        Ok(last.clone())
    })?
    .into_any())
}

#[pyfunction]
pub fn advanced_wma<'py>(values: &Obj<'py>, n: &Obj<'py>) -> PyResult<List<'py>> {
    let py = values.py();
    let zero = 0.into_bound_py_any(py)?;
    let mut weighted = zero.clone();
    let mut total = zero.clone();
    let mut valid = 0i64;
    map(values, |i, v| {
        let index = i.into_bound_py_any(py)?;
        let current = if v.is_truthy()? { &v } else { &zero };
        let weight = if index.lt(n)? {
            index.add(1)?
        } else {
            n.clone()
        };
        weighted = weighted.add(weight.mul(current)?)?;
        let mut prior = zero.clone();
        if index.ge(n)? {
            weighted = weighted.sub(&total)?;
            let old = values.get_item(index.sub(n)?)?;
            valid -= i64::from(!old.is_none());
            if old.is_truthy()? {
                prior = old;
            }
        }
        total = total.add(current.sub(prior)?)?;
        valid += i64::from(!v.is_none());
        if index.ge(n.sub(1)?)? && n.eq(valid)? {
            weighted.div(n.mul(n.add(1)?)?.div(2)?)
        } else {
            Ok(py.None().into_bound(py))
        }
    })
}

#[pyfunction]
pub fn advanced_rsi<'py>(close: &Obj<'py>, n: &Obj<'py>, rma: &Obj<'py>) -> PyResult<List<'py>> {
    let py = close.py();
    let zero = 0.into_bound_py_any(py)?;
    let hundred = 100.into_bound_py_any(py)?;
    let one = 1.into_bound_py_any(py)?;
    let average = |loss| -> PyResult<Obj<'py>> {
        let series = map(close, |i, x| {
            if i == 0 {
                return Ok(py.None().into_bound(py));
            }
            let previous = close.get_item(i - 1)?;
            let d = if loss {
                previous.sub(x)?
            } else {
                x.sub(previous)?
            };
            Ok(if d.gt(&zero)? { d } else { zero.clone() })
        })?;
        rma.call1((series, n))
    };
    let gain = average(false)?;
    let loss = average(true)?;
    let out = PyList::empty(py);
    for (g, l) in gain.try_iter()?.zip(loss.try_iter()?) {
        let (g, l) = (g?, l?);
        out.append(if g.is_none() {
            g
        } else if !l.is_truthy()? {
            if g.is_truthy()? {
                hundred.clone()
            } else {
                50.into_bound_py_any(py)?
            }
        } else {
            hundred.sub(hundred.div(one.add(g.div(l)?)?)?)?
        })?;
    }
    Ok(out)
}

#[pyfunction]
pub fn advanced_atr<'py>(bars: &Obj<'py>, n: &Obj<'py>, rma: &Obj<'py>) -> PyResult<Obj<'py>> {
    let max = bars.py().import("builtins")?.getattr("max")?;
    let ranges = map(bars, |i, b| {
        let spread = b.get_item("high")?.sub(b.get_item("low")?)?;
        if i == 0 {
            return Ok(spread);
        }
        let prev = || bars.get_item(i - 1)?.get_item("close");
        max.call1((
            spread,
            b.get_item("high")?.sub(prev()?)?.abs()?,
            b.get_item("low")?.sub(prev()?)?.abs()?,
        ))
    })?;
    rma.call1((ranges, n))
}

#[pyfunction]
pub fn advanced_kdj_signals<'py>(ks: &Obj<'py>, ds: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = ks.py();
    let lines = [PyList::empty(py), PyList::empty(py), PyList::empty(py)];
    let (mut low, mut high) = (0usize, 0usize);
    let builtins = py.import("builtins")?;
    for (i, (k, d)) in ks.try_iter()?.zip(ds.try_iter()?).enumerate() {
        let (k, d) = (k?, d?);
        let ready = !k.is_none() && !d.is_none();
        low = if ready && builtins.call_method1("max", (&k, &d))?.le(25)? {
            low + 1
        } else {
            0
        };
        high = if ready && builtins.call_method1("min", (&k, &d))?.ge(75)? {
            high + 1
        } else {
            0
        };
        let (mut gold, mut dead) = (false, false);
        if ready && i > 0 && !ks.get_item(i - 1)?.is_none() && !ds.get_item(i - 1)?.is_none() {
            let old_d = ds.get_item(i - 1)?;
            let before = ks.get_item(i - 1)?.sub(&old_d)?;
            let after = k.sub(&d)?;
            if (before.le(0)? && after.gt(0)?) || (before.ge(0)? && after.lt(0)?) {
                let fraction = before.div(before.sub(&after)?)?;
                let height = old_d.add(fraction.mul(d.sub(&old_d)?)?)?;
                gold = after.gt(0)? && height.le(25)?;
                dead = after.lt(0)? && height.ge(75)?;
            }
        }
        for (line, active) in lines
            .iter()
            .zip([gold, dead, !gold && !dead && low.max(high) >= 3])
        {
            line.append(active.then_some(1))?;
        }
    }
    let out = PyDict::new(py);
    for (label, values) in ["低位金叉", "高位死叉", "连续极值"].into_iter().zip(lines) {
        out.set_item(label, values)?;
    }
    Ok(out)
}

#[pyfunction]
pub fn advanced_nine<'py>(bars: &Obj<'py>, fast: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = bars.py();
    let out = PyDict::new(py);
    if !fast.is_none() && bars.is_exact_instance_of::<PyList>() {
        let mut have_close = true;
        for row in bars.try_iter()? {
            if !row?.contains("close")? {
                have_close = false;
                break;
            }
        }
        if have_close {
            let close = map(bars, |_, b| b.get_item("close"))?;
            let counts = fast.call1((close,))?;
            if !counts.is_none() {
                for (positive, label) in [(true, "上涨计数"), (false, "下跌计数")] {
                    out.set_item(
                        label,
                        map(&counts, |_, v| {
                            if v.is_truthy()? {
                                if positive && v.gt(0)? {
                                    return Ok(v);
                                }
                                if !positive && v.lt(0)? {
                                    return v.neg();
                                }
                            }
                            Ok(py.None().into_bound(py))
                        })?,
                    )?;
                }
                return Ok(out);
            }
        }
    }
    let size = bars.len()?;
    let (mut up, mut down) = (vec![None; size], vec![None; size]);
    let finite = py.import("math")?.getattr("isfinite")?;
    for i in 4..size {
        let current = bars.get_item(i)?.get_item("close")?;
        let prior = bars.get_item(i - 4)?.get_item("close")?;
        if current.is_none()
            || prior.is_none()
            || !finite.call1((&current,))?.is_truthy()?
            || !finite.call1((&prior,))?.is_truthy()?
            || current.eq(&prior)?
        {
            continue;
        }
        let side = if current.gt(prior)? {
            &mut up
        } else {
            &mut down
        };
        side[i] = Some(side[i - 1].unwrap_or(0) % 9 + 1);
    }
    out.set_item("上涨计数", up)?;
    out.set_item("下跌计数", down)?;
    Ok(out)
}

#[pyfunction]
pub fn advanced_aroon<'py>(
    bars: &Obj<'py>,
    high: &List<'py>,
    low: &List<'py>,
    n: usize,
    fast: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = bars.py();
    let out = PyDict::new(py);
    let count = bars.len()?;
    if !fast.is_none() && count == high.len() && count == low.len() {
        let up = fast.call1((high, n, true))?;
        let down = fast.call1((low, n, false))?;
        if !up.is_none() && !down.is_none() {
            out.set_item("up", up)?;
            out.set_item("down", down)?;
            return Ok(out);
        }
    }
    let (mut up, mut down) = (vec![None; count], vec![None; count]);
    for i in n..count {
        let (mut hi, mut lo) = (i, i);
        for j in (i - n..i).rev() {
            if high.get_item(j)?.gt(high.get_item(hi)?)? {
                hi = j;
            }
            if low.get_item(j)?.lt(low.get_item(lo)?)? {
                lo = j;
            }
        }
        up[i] = Some((100 * (hi - (i - n))) as f64 / n as f64);
        down[i] = Some((100 * (lo - (i - n))) as f64 / n as f64);
    }
    out.set_item("up", up)?;
    out.set_item("down", down)?;
    Ok(out)
}
