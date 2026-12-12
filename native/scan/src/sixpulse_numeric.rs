//! SixPulse calculations and configuration for input outside the finite OHLCV vector kernel.
use crate::basic_indicators::pair;
use crate::extra_numeric::{column, extra_average, extra_extreme, map};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList, PySet, PyString, PyTuple},
    IntoPyObjectExt,
};
type Obj<'py> = Bound<'py, PyAny>;
type List<'py> = Bound<'py, PyList>;
const ROWS: [&str; 6] = ["MACD", "KDJ", "RSI", "LWR", "BBI", "MTM"];

#[pyfunction]
pub fn sixpulse_settings<'py>(inputs: &Obj<'py>) -> PyResult<Bound<'py, PyTuple>> {
    let py = inputs.py();
    let enabled = inputs.call_method1("get", ("enabled", PyList::new(py, ROWS)?))?;
    let invalid = || PyValueError::new_err("请勾选至少一项不重复的六脉指标");
    let labels = enabled.downcast::<PyList>().map_err(|_| invalid())?;
    let n = enabled.len()?;
    if n == 0 {
        return Err(invalid());
    }
    let allowed = PyTuple::new(py, ROWS)?;
    for x in labels {
        if !x.is_instance_of::<PyString>() || !allowed.contains(&x)? {
            return Err(invalid());
        }
    }
    let unique = py.get_type::<PySet>().call1((&enabled,))?;
    if unique.len()? != n {
        return Err(invalid());
    }
    let enter = inputs.call_method1("get", ("enterReds", 5.min(n)))?;
    let leave = inputs.call_method1("get", ("exitGreens", 3.min(n)))?;
    let int = py.get_type::<PyInt>();
    for x in [&enter, &leave] {
        if x.is_instance_of::<PyBool>()
            || !(x.is_instance_of::<PyInt>() || x.is_instance_of::<PyFloat>())
            || !x.ge(1)?
            || !x.le(n)?
            || int.call1((x,))?.ne(x)?
        {
            return Err(PyValueError::new_err(format!("提示门槛须为 1–{n} 的整数")));
        }
    }
    if enter.add(&leave)?.le(n)? {
        return Err(PyValueError::new_err(
            "上车红数 + 下车绿数须大于参与指标数，避免同根冲突",
        ));
    }
    let confirm = inputs.call_method1("get", ("confirm", "next_bar"))?;
    if !confirm.eq("next_bar")? && !confirm.eq("live")? {
        return Err(PyValueError::new_err("确认方式不正确"));
    }
    PyTuple::new(
        py,
        [enabled, int.call1((enter,))?, int.call1((leave,))?, confirm],
    )
}

#[pyfunction]
#[pyo3(signature=(values,n,exponential=false))]
pub fn sixpulse_smooth<'py>(
    values: &Obj<'py>,
    n: &Obj<'py>,
    exponential: bool,
) -> PyResult<List<'py>> {
    let py = values.py();
    let alpha = if exponential {
        2.into_bound_py_any(py)?.div(n.add(1)?)?
    } else {
        1.into_bound_py_any(py)?.div(n)?
    };
    let mut last = py.None().into_bound(py);
    map(values, |_, x| {
        if x.is_none() {
            return Ok(x);
        }
        last = if last.is_none() {
            x
        } else {
            last.add(x.sub(&last)?.mul(&alpha)?)?
        };
        Ok(last.clone())
    })
}

#[pyfunction]
pub fn sixpulse_ratio<'py>(a: &Obj<'py>, b: &Obj<'py>, scale: &Obj<'py>) -> PyResult<List<'py>> {
    pair(a, b, |x, y| {
        if x.is_none() || y.is_none() || y.eq(0)? {
            Ok(a.py().None().into_bound(a.py()))
        } else {
            scale.mul(x)?.div(y)
        }
    })
}

#[pyfunction]
pub fn sixpulse_scalar<'py>(bars: &Obj<'py>, p: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = bars.py();
    let none = || py.None().into_bound(py);
    let builtins = py.import("builtins")?;
    let (close, high, low) = (
        column(bars, "close")?,
        column(bars, "high")?,
        column(bars, "low")?,
    );
    let smooth = |values: &List<'py>, field: &str, exponential| {
        sixpulse_smooth(values, &p.get_item(field)?, exponential)
    };
    let ratio = |a: &List<'py>, b: &List<'py>| sixpulse_ratio(a, b, &100.into_bound_py_any(py)?);
    let fast = smooth(&close, "fast", true)?;
    let slow = smooth(&close, "slow", true)?;
    let diff = pair(&fast, &slow, |x, y| x.sub(y))?;
    let dea = smooth(&diff, "signal", true)?;
    let stochastic = |field, negative| -> PyResult<List<'py>> {
        let n = p.get_item(field)?;
        let hi = extra_extreme(&high, &n, true)?;
        let lo = extra_extreme(&low, &n, false)?;
        let numer = PyList::empty(py);
        for ((x, a), b) in close.iter().zip(hi.iter()).zip(lo.iter()) {
            numer.append(if a.is_none() {
                none()
            } else {
                x.sub(if negative { a } else { b })?
            })?;
        }
        let denom = pair(
            &hi,
            &lo,
            |a, b| if a.is_none() { Ok(none()) } else { a.sub(b) },
        )?;
        ratio(&numer, &denom)
    };
    let k = smooth(&stochastic("kdjPeriod", false)?, "smoothK", false)?;
    let d = smooth(&k, "smoothD", false)?;
    let change = map(&close, |i, x| {
        if i == 0 {
            Ok(none())
        } else {
            x.sub(close.get_item(i - 1)?)
        }
    })?;
    let up = map(&change, |_, x| {
        if x.is_none() {
            Ok(x)
        } else {
            builtins.call_method1("max", (x, 0))
        }
    })?;
    let absolute = map(&change, |_, x| if x.is_none() { Ok(x) } else { x.abs() })?;
    let rsi = |field| {
        ratio(
            &smooth(&up, field, false)?,
            &smooth(&absolute, field, false)?,
        )
    };
    let (rsi1, rsi2) = (rsi("rsiFast")?, rsi("rsiSlow")?);
    let lwr1 = smooth(&stochastic("lwrPeriod", true)?, "lwrSmooth1", false)?;
    let lwr2 = smooth(&lwr1, "lwrSmooth2", false)?;
    let means = (1..=4)
        .map(|i| extra_average(&close, &p.get_item(format!("bbi{i}"))?))
        .collect::<PyResult<Vec<_>>>()?;
    let bbi = map(&close, |i, _| {
        let terms = PyList::empty(py);
        for mean in &means {
            let v = mean.get_item(i)?;
            if v.is_none() {
                return Ok(v);
            }
            terms.append(v)?;
        }
        builtins.call_method1("sum", (terms,))?.div(4)
    })?;
    let momentum = |n, m| {
        let twice = |s: &List<'py>| smooth(&smooth(s, n, true)?, m, true);
        ratio(&twice(&change)?, &twice(&absolute)?)
    };
    let mms = momentum("mtmFast", "mtmFastSmooth")?;
    let mmm = momentum("mtmSlow", "mtmSlowSmooth")?;
    let out = PyDict::new(py);
    for (label, (a, b)) in ROWS.into_iter().zip([
        (&diff, &dea),
        (&k, &d),
        (&rsi1, &rsi2),
        (&lwr1, &lwr2),
        (&close, &bbi),
        (&mms, &mmm),
    ]) {
        out.set_item(
            label,
            pair(a, b, |x, y| {
                if x.is_none() || y.is_none() {
                    Ok(none())
                } else {
                    i32::from(x.gt(y)?).into_bound_py_any(py)
                }
            })?,
        )?;
    }
    out.set_item(
        "SCORE",
        map(&close, |i, _| {
            let mut score = 0i32;
            for row in ROWS {
                let v = out.as_any().get_item(row)?.get_item(i)?;
                if v.is_none() {
                    return Ok(v);
                }
                score += v.extract::<i32>()?;
            }
            score.into_bound_py_any(py)
        })?,
    )?;
    for (label, line) in [
        ("DIFF", diff),
        ("DEA", dea),
        ("K", k),
        ("D", d),
        ("RSI1", rsi1),
        ("RSI2", rsi2),
        ("LWR1", lwr1),
        ("LWR2", lwr2),
        ("BBI_VALUE", bbi),
        ("MMS", mms),
        ("MMM", mmm),
    ] {
        out.set_item(label, line)?;
    }
    Ok(out)
}

fn vector_votes(values: &Obj<'_>, names: &[Obj<'_>], size: usize) -> Option<Vec<Vec<Option<f64>>>> {
    let dict = values.downcast_exact::<PyDict>().ok()?;
    names
        .iter()
        .map(|name| {
            let row = dict.get_item(name).ok()??;
            let row = row.downcast_exact::<PyList>().ok()?;
            if row.len() != size {
                return None;
            }
            row.iter()
                .map(|x| {
                    if x.is_none() {
                        return Some(None);
                    }
                    let vote = x.downcast_exact::<PyInt>().ok()?.extract::<u8>().ok()?;
                    (vote <= 1).then_some(Some(f64::from(vote)))
                })
                .collect()
        })
        .collect()
}

#[pyfunction]
pub fn sixpulse_signal_values<'py>(
    values: &Obj<'py>,
    inputs: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = values.py();
    let config = sixpulse_settings(inputs)?;
    let enabled = config.get_item(0)?;
    let enter = config.get_item(1)?.extract::<i64>()?;
    let leave = config.get_item(2)?.extract::<i64>()?;
    let live = config.get_item(3)?.eq("live")?;
    let size = values.get_item("MACD")?.len()?;
    let names = enabled.try_iter()?.collect::<PyResult<Vec<_>>>()?;
    if let Some(votes) = vector_votes(values, &names, size) {
        let signals =
            crate::sixpulse::sixpulse_signals(py, votes, enter as f64, leave as f64, live)?;
        let out = values.downcast::<PyDict>()?.copy()?;
        out.set_item("SCORE", signals.as_any().get_item("REDS")?)?;
        out.update(signals.as_mapping())?;
        return Ok(out);
    }
    let (reds, greens, entry, exit, state) = (
        PyList::empty(py),
        PyList::empty(py),
        PyList::empty(py),
        PyList::empty(py),
        PyList::empty(py),
    );
    let sum = py.import("builtins")?.getattr("sum")?;
    let mut holding = false;
    for i in 0..size {
        let votes = PyList::empty(py);
        for name in &names {
            let x = values.get_item(name)?.get_item(i)?;
            if x.is_none() {
                break;
            }
            votes.append(x)?;
        }
        let valid = votes.len() == names.len();
        let red = if valid {
            sum.call1((votes,))?
        } else {
            py.None().into_bound(py)
        };
        let green = if valid {
            names.len().into_bound_py_any(py)?.sub(&red)?
        } else {
            py.None().into_bound(py)
        };
        reds.append(&red)?;
        greens.append(&green)?;
        if !valid || (!live && i + 1 == size) {
            for line in [&entry, &exit, &state] {
                line.append(py.None())?;
            }
        } else {
            let buy = !holding && red.ge(enter)?;
            let sell = holding && green.ge(leave)?;
            if buy {
                holding = true;
            } else if sell {
                holding = false;
            }
            entry.append(i32::from(buy))?;
            exit.append(i32::from(sell))?;
            state.append(i32::from(holding))?;
        }
    }
    let out = PyDict::new(py);
    for key in values.call_method0("keys")?.try_iter()? {
        let key = key?;
        out.set_item(&key, values.get_item(&key)?)?;
    }
    out.set_item("SCORE", &reds)?;
    out.set_item("REDS", reds)?;
    out.set_item("GREENS", greens)?;
    out.set_item("ENTRY", entry)?;
    out.set_item("EXIT", exit)?;
    out.set_item("STATE", state)?;
    Ok(out)
}
