//! Numeric compatibility path for the eleven OHLCV indicators. Keep Python's integer
//! precision, operand order, sentinels and version-specific sum on non-vector inputs.
use nas_market_indicators::extra::Indicator;
use pyo3::{
    exceptions::{PyIndexError, PyValueError},
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList},
    IntoPyObjectExt,
};
use std::collections::VecDeque;

type Obj<'py> = Bound<'py, PyAny>;
type List<'py> = Bound<'py, PyList>;

pub(super) fn map<'py>(
    values: &Obj<'py>,
    mut f: impl FnMut(usize, Obj<'py>) -> PyResult<Obj<'py>>,
) -> PyResult<List<'py>> {
    let out = PyList::empty(values.py());
    for (i, v) in values.try_iter()?.enumerate() {
        out.append(f(i, v?)?)?;
    }
    Ok(out)
}
pub(super) fn column<'py>(rows: &Obj<'py>, key: &str) -> PyResult<List<'py>> {
    map(rows, |_, v| v.get_item(key))
}

#[pyfunction]
pub fn extra_period(params: &Obj<'_>, key: &str, default: &Obj<'_>) -> PyResult<usize> {
    let value = params.call_method1("get", (key, default))?;
    if !value.is_instance_of::<PyBool>()
        && (value.is_instance_of::<PyInt>() || value.is_instance_of::<PyFloat>())
        && value.ge(1)?
        && value.le(2000)?
    {
        let n = params.py().get_type::<PyInt>().call1((&value,))?;
        if n.eq(value)? {
            return n.extract();
        }
    }
    Err(PyValueError::new_err(format!("{key} 须为 1–2000 的整数")))
}

#[pyfunction]
pub fn extra_rolling_sum<'py>(values: &Obj<'py>, n: &Obj<'py>) -> PyResult<List<'py>> {
    let py = values.py();
    let mut total = 0.into_bound_py_any(py)?;
    let mut valid = 0i64;
    map(values, |i, value| {
        if !value.is_none() {
            total = total.add(value)?;
            valid += 1;
        }
        let index = i.into_bound_py_any(py)?;
        if index.ge(n)? {
            let old = values.get_item(index.sub(n)?)?;
            if !old.is_none() {
                total = total.sub(old)?;
                valid -= 1;
            }
        }
        Ok(if index.ge(n.sub(1)?)? && n.eq(valid)? {
            total.clone()
        } else {
            py.None().into_bound(py)
        })
    })
}

#[pyfunction]
pub fn extra_average<'py>(values: &Obj<'py>, n: &Obj<'py>) -> PyResult<List<'py>> {
    map(extra_rolling_sum(values, n)?.as_any(), |_, v| {
        if v.is_none() {
            Ok(v)
        } else {
            v.div(n)
        }
    })
}

#[pyfunction]
pub fn extra_extreme<'py>(values: &Obj<'py>, n: &Obj<'py>, high: bool) -> PyResult<List<'py>> {
    let py = values.py();
    let mut q: VecDeque<usize> = VecDeque::new();
    map(values, |i, v| {
        while let Some(&j) = q.back() {
            let left = values.get_item(j)?;
            if !(if high { left.le(&v)? } else { left.ge(&v)? }) {
                break;
            }
            q.pop_back();
        }
        q.push_back(i);
        let index = i.into_bound_py_any(py)?;
        let cutoff = index.sub(n)?;
        loop {
            let front = *q
                .front()
                .ok_or_else(|| PyIndexError::new_err("deque index out of range"))?;
            if cutoff.lt(front)? {
                break;
            }
            q.pop_front();
        }
        if index.ge(n.sub(1)?)? {
            values.get_item(q[0])
        } else {
            Ok(py.None().into_bound(py))
        }
    })
}

fn volume_ratio<'py>(flow: &List<'py>, volume: &List<'py>, n: &Obj<'py>) -> PyResult<List<'py>> {
    let sums = extra_rolling_sum(flow.as_any(), n)?;
    let volumes = extra_rolling_sum(volume.as_any(), n)?;
    map(sums.as_any(), |i, v| {
        let vol = volumes.get_item(i)?;
        if v.is_none() || !vol.is_truthy()? {
            Ok(n.py().None().into_bound(n.py()))
        } else {
            v.div(vol)
        }
    })
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub fn extra_lines<'py>(
    bars: &Obj<'py>,
    name: &str,
    params: &Obj<'py>,
    default: usize,
    fast: &Obj<'py>,
    compensated: bool,
) -> PyResult<Obj<'py>> {
    let py = bars.py();
    let none = || py.None().into_bound(py);
    let close = column(bars, "close")?;
    let volume = column(bars, "volume")?;
    let period = |key, default: usize| extra_period(params, key, &default.into_bound_py_any(py)?);
    let size = period("period", default)?;
    let n = size.into_bound_py_any(py)?;
    if !fast.is_none() && bars.is_exact_instance_of::<PyList>() {
        let smoothing = if name == "STOCH" {
            period("smoothK", Indicator::SMOOTHING)
                .and_then(|k| Ok((k, period("smoothD", Indicator::SMOOTHING)?)))
        } else {
            Ok((1, 1))
        };
        match smoothing {
            Ok((k, d)) => {
                let lines = fast.call1((bars, name, size, k, d, compensated))?;
                if !lines.is_none() {
                    return Ok(lines);
                }
            }
            Err(e) if e.is_instance_of::<PyValueError>(py) => {}
            Err(e) => return Err(e),
        }
    }
    let result = PyDict::new(py);
    let zero = 0.into_bound_py_any(py)?;
    let hundred = 100.into_bound_py_any(py)?;
    let builtin = py.import("builtins")?;
    match name {
        "VORTEX" => {
            let tr = map(bars, |i, b| {
                if i == 0 {
                    return Ok(none());
                }
                let prior = close.get_item(i - 1)?;
                let hi = b.get_item("high")?;
                let lo = b.get_item("low")?;
                builtin.call_method1(
                    "max",
                    (hi.sub(&lo)?, hi.sub(&prior)?.abs()?, lo.sub(prior)?.abs()?),
                )
            })?;
            let denominator = extra_rolling_sum(tr.as_any(), &n)?;
            for (key, current, previous) in [("VI+", "high", "low"), ("VI-", "low", "high")] {
                let movement = map(bars, |i, b| {
                    if i == 0 {
                        Ok(none())
                    } else {
                        b.get_item(current)?
                            .sub(bars.get_item(i - 1)?.get_item(previous)?)?
                            .abs()
                    }
                })?;
                let sums = extra_rolling_sum(movement.as_any(), &n)?;
                result.set_item(
                    key,
                    map(sums.as_any(), |i, v| {
                        let total = denominator.get_item(i)?;
                        if v.is_none() || total.is_none() || total.le(0)? {
                            Ok(none())
                        } else {
                            v.div(total)
                        }
                    })?,
                )?;
            }
        }
        "OBV" => {
            let mut total = zero.clone();
            let values = map(close.as_any(), |i, v| {
                if i > 0 {
                    let prev = close.get_item(i - 1)?;
                    let sign = if v.gt(&prev)? {
                        1
                    } else if v.lt(prev)? {
                        -1
                    } else {
                        0
                    };
                    total = total.add(sign.into_bound_py_any(py)?.mul(volume.get_item(i)?)?)?;
                }
                Ok(total.clone())
            })?;
            result.set_item("main", values)?;
        }
        "WMA" => {
            let (mut weighted, mut total) = (zero.clone(), zero.clone());
            result.set_item(
                "main",
                map(close.as_any(), |i, v| {
                    weighted = weighted.add((i + 1).min(size).into_bound_py_any(py)?.mul(&v)?)?;
                    if i >= size {
                        weighted = weighted.sub(&total)?;
                    }
                    let old = if i >= size {
                        close.get_item(i - size)?
                    } else {
                        zero.clone()
                    };
                    total = total.add(v.sub(old)?)?;
                    if i + 1 >= size {
                        weighted.div((size * (size + 1)) as f64 / 2.)
                    } else {
                        Ok(none())
                    }
                })?,
            )?;
        }
        "VWMA" | "CMF" => {
            let flow = if name == "VWMA" {
                let products = PyList::empty(py);
                for (c, v) in close.iter().zip(volume.iter()) {
                    products.append(c.mul(v)?)?;
                }
                products
            } else {
                map(bars, |_, b| {
                    let hi = b.get_item("high")?;
                    let lo = b.get_item("low")?;
                    if hi.eq(&lo)? {
                        Ok(zero.clone())
                    } else {
                        2.into_bound_py_any(py)?
                            .mul(b.get_item("close")?)?
                            .sub(&hi)?
                            .sub(&lo)?
                            .div(hi.sub(lo)?)?
                            .mul(b.get_item("volume")?)
                    }
                })?
            };
            result.set_item("main", volume_ratio(&flow, &volume, &n)?)?;
        }
        "ROC" | "MOM" => {
            result.set_item(
                "main",
                map(close.as_any(), |i, v| {
                    if i < size {
                        return Ok(none());
                    }
                    let prior = close.get_item(i - size)?;
                    if name == "MOM" {
                        v.sub(prior)
                    } else if prior.is_truthy()? {
                        hundred.mul(v.sub(&prior)?)?.div(prior)
                    } else {
                        Ok(none())
                    }
                })?,
            )?;
        }
        "CCI" => {
            let tp = map(bars, |_, b| {
                b.get_item("high")?
                    .add(b.get_item("low")?)?
                    .add(b.get_item("close")?)?
                    .div(3)
            })?;
            let means = extra_average(tp.as_any(), &n)?;
            result.set_item(
                "main",
                map(tp.as_any(), |i, v| {
                    let mean = means.get_item(i)?;
                    if mean.is_none() {
                        return Ok(none());
                    }
                    let parts = map(tp.get_slice(i + 1 - size, i + 1).as_any(), |_, x| {
                        x.sub(&mean)?.abs()
                    })?;
                    let dev = builtin.call_method1("sum", (parts,))?.div(size)?;
                    let tolerance = f64::EPSILON
                        .into_bound_py_any(py)?
                        .mul(builtin.call_method1("max", (1, v.abs()?, mean.abs()?))?)?
                        .mul(8)?;
                    if dev.gt(tolerance)? {
                        v.sub(mean)?.div(0.015.into_bound_py_any(py)?.mul(dev)?)
                    } else {
                        Ok(zero.clone())
                    }
                })?,
            )?;
        }
        _ => {
            let high = extra_extreme(column(bars, "high")?.as_any(), &n, true)?;
            let low = extra_extreme(column(bars, "low")?.as_any(), &n, false)?;
            if name == "DC" {
                result.set_item("upper", &high)?;
                result.set_item(
                    "mid",
                    map(high.as_any(), |i, h| {
                        if h.is_none() {
                            Ok(none())
                        } else {
                            h.add(low.get_item(i)?)?.div(2)
                        }
                    })?,
                )?;
                result.set_item("lower", low)?;
            } else {
                let raw = map(high.as_any(), |i, h| {
                    let lo = low.get_item(i)?;
                    if h.is_none() || h.eq(&lo)? {
                        return Ok(none());
                    }
                    let c = close.get_item(i)?;
                    if name == "WR" {
                        (-100)
                            .into_bound_py_any(py)?
                            .mul(h.sub(c)?)?
                            .div(h.sub(lo)?)
                    } else {
                        hundred.mul(c.sub(&lo)?)?.div(h.sub(lo)?)
                    }
                })?;
                if name == "WR" {
                    result.set_item("main", raw)?;
                } else {
                    let k = extra_average(
                        raw.as_any(),
                        &period("smoothK", Indicator::SMOOTHING)?.into_bound_py_any(py)?,
                    )?;
                    let d = extra_average(
                        k.as_any(),
                        &period("smoothD", Indicator::SMOOTHING)?.into_bound_py_any(py)?,
                    )?;
                    result.set_item("k", k)?;
                    result.set_item("d", d)?;
                }
            }
        }
    }
    Ok(result.into_any())
}
