//! SixPulse plan prices for arbitrary-precision cents and object-valued bars.
//! Ordinary OHLC vectors use the same Forecast as the chart. This path keeps
//! Python numeric operations for integer precision and overloaded arithmetic.
use crate::{
    extra_numeric::{column, map},
    sixpulse::{sixpulse_boundary, sixpulse_lines},
    sixpulse_numeric::{sixpulse_scalar, sixpulse_smooth},
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PySet, PySlice},
    IntoPyObjectExt,
};

type Obj<'py> = Bound<'py, PyAny>;
fn tail<'py>(values: &Obj<'py>) -> PyResult<Obj<'py>> {
    values.get_item(-1)
}
fn step<'py>(old: &Obj<'py>, x: &Obj<'py>, n: &Obj<'py>, ema: bool) -> PyResult<Obj<'py>> {
    if x.is_none() || old.is_none() {
        return Ok(x.clone());
    }
    let alpha = if ema {
        2.into_bound_py_any(x.py())?.div(n.add(1)?)?
    } else {
        1.into_bound_py_any(x.py())?.div(n)?
    };
    old.add(x.sub(old)?.mul(alpha)?)
}

fn cross<'py>(a: &[Obj<'py>; 2], b: &[Obj<'py>; 2]) -> PyResult<Obj<'py>> {
    if a[1].is_truthy()? && b[1].is_truthy()? {
        a[0].mul(&b[1])?.sub(b[0].mul(&a[1])?)
    } else {
        Ok(a[0].py().None().into_bound(a[0].py()))
    }
}

#[pyfunction]
pub fn plan_six_boundary<'py>(
    bars: &Obj<'py>,
    condition: &Obj<'py>,
    defaults: &Bound<'py, PyDict>,
    compensated: bool,
) -> PyResult<Obj<'py>> {
    let py = bars.py();
    let none = || py.None().into_bound(py);
    let params = defaults.copy()?;
    params.call_method1("update", (condition.get_item("params")?,))?;
    if let Ok(rows) = bars.downcast::<PyList>() {
        let threshold = condition.call_method1("get", ("threshold",))?;
        if !rows.is_empty()
            && condition.contains("signal")?
            && (threshold.is_exact_instance_of::<PyInt>()
                || threshold.is_exact_instance_of::<PyFloat>())
        {
            let (handled, result) = sixpulse_boundary(
                py,
                rows,
                &params,
                condition.get_item("signal")?.eq("reds")?,
                threshold.extract()?,
                compensated,
            )?;
            if handled {
                return result.into_bound_py_any(py);
            }
        }
    }
    let p = |k: &str| params.as_any().get_item(k);
    let last = tail(bars)?;
    let history = bars.get_item(PySlice::new(py, 0, -1, 1))?;
    for name in ["kdjPeriod", "lwrPeriod", "bbi1", "bbi2", "bbi3", "bbi4"] {
        if p(name)?.gt(bars.len()?)? {
            return Ok(none());
        }
    }
    if history.len()? < 2 {
        return Ok(none());
    }
    let values = match history.downcast::<PyList>() {
        Ok(rows) => sixpulse_lines(py, rows, &params, compensated)?,
        Err(_) => None,
    };
    let values = if let Some(v) = values {
        v
    } else {
        sixpulse_scalar(&history, &params)?
    };
    let prior = |key: &str| tail(&values.as_any().get_item(key)?);
    let builtins = py.import("builtins")?;
    let close = column(&history, "close")?;
    let previous = tail(&close)?;
    let changes = map(&close, |i, c| {
        if i == 0 {
            Ok(none())
        } else {
            c.sub(close.get_item(i - 1)?)
        }
    })?;
    let magnitude = map(&changes, |_, x| if x.is_none() { Ok(x) } else { x.abs() })?;
    let up = map(&changes, |_, x| {
        if x.is_none() {
            Ok(x)
        } else {
            builtins.call_method1("max", (0, x))
        }
    })?;
    let smooth = |line: &Obj<'py>, key: &str, ema| sixpulse_smooth(line, &p(key)?, ema);
    let fast = tail(smooth(&close, "fast", true)?.as_any())?;
    let slow = tail(smooth(&close, "slow", true)?.as_any())?;
    let mut rsi = Vec::new();
    for key in ["rsiFast", "rsiSlow"] {
        rsi.push((
            p(key)?,
            tail(smooth(&up, key, false)?.as_any())?,
            tail(smooth(&magnitude, key, false)?.as_any())?,
        ));
    }
    let mut momentum = Vec::new();
    for (n, m) in [("mtmFast", "mtmFastSmooth"), ("mtmSlow", "mtmSlowSmooth")] {
        let a = smooth(&changes, n, true)?;
        let b = smooth(&magnitude, n, true)?;
        momentum.push((
            p(n)?,
            p(m)?,
            tail(&a)?,
            tail(&b)?,
            tail(smooth(&a, m, true)?.as_any())?,
            tail(smooth(&b, m, true)?.as_any())?,
        ));
    }
    let points = PySet::empty(py)?;
    points.add(0)?;
    points.add(&previous)?;
    points.add(last.get_item("low")?)?;
    points.add(last.get_item("high")?)?;
    let mut bounds = Vec::new();
    for (period, neg, a, b, n, m) in [
        ("kdjPeriod", false, "K", "D", "smoothK", "smoothD"),
        (
            "lwrPeriod",
            true,
            "LWR1",
            "LWR2",
            "lwrSmooth1",
            "lwrSmooth2",
        ),
    ] {
        let window =
            bars.get_item(builtins.call_method1("slice", (p(period)?.neg()?, py.None()))?)?;
        let low = builtins.call_method1("min", (column(&window, "low")?,))?;
        let high = builtins.call_method1("max", (column(&window, "high")?,))?;
        points.add(&low)?;
        points.add(&high)?;
        bounds.push((low, high, neg, prior(a)?, prior(b)?, p(n)?, p(m)?));
    }
    let mut means = Vec::new();
    for key in ["bbi1", "bbi2", "bbi3", "bbi4"] {
        let n = p(key)?;
        let total = if n.gt(1)? {
            let slice = builtins.call_method1("slice", (n.sub(1)?.neg()?, py.None()))?;
            builtins.call_method1("sum", (close.as_any().get_item(slice)?,))?
        } else {
            0.into_bound_py_any(py)?
        };
        means.push((n, total));
    }
    let margins = |price: &Obj<'py>| -> PyResult<Vec<Obj<'py>>> {
        let delta = price.sub(&previous)?;
        let diff =
            step(&fast, price, &p("fast")?, true)?.sub(step(&slow, price, &p("slow")?, true)?)?;
        let mut result = vec![diff.sub(step(&prior("DEA")?, &diff, &p("signal")?, true)?)?];
        for (low, high, neg, a, b, n, m) in &bounds {
            let low = builtins.call_method1("min", (low, price))?;
            let high = builtins.call_method1("max", (high, price))?;
            let width = high.sub(&low)?;
            if !width.is_truthy()? {
                result.push(none());
                continue;
            }
            let value = 100
                .into_bound_py_any(py)?
                .mul(price.sub(if *neg { high } else { low })?)?
                .div(&width)?;
            let first = step(a, &value, n, false)?;
            let second = step(b, &first, m, false)?;
            result.push(first.sub(second)?.mul(width)?);
        }
        let positive = builtins.call_method1("max", (0, &delta))?;
        let abs = delta.abs()?;
        let mut pairs = Vec::new();
        for (n, a, b) in &rsi {
            pairs.push([step(a, &positive, n, false)?, step(b, &abs, n, false)?]);
        }
        result.push(cross(&pairs[0], &pairs[1])?);
        pairs.clear();
        for (n, m, a, b, c, d) in &momentum {
            pairs.push([
                step(c, &step(a, &delta, n, true)?, m, true)?,
                step(d, &step(b, &abs, n, true)?, m, true)?,
            ]);
        }
        result.push(cross(&pairs[0], &pairs[1])?);
        let terms = PyList::empty(py);
        for (n, total) in &means {
            terms.append(total.add(price)?.div(n)?)?;
        }
        result.push(price.sub(builtins.call_method1("sum", (terms,))?.div(4)?)?);
        Ok(result)
    };
    // Between observed extrema the six margins are affine. Check the cents
    // bracketing each root, then choose the nearest actual vote transition.
    let points = builtins.call_method1("sorted", (points,))?;
    let candidates = PySet::empty(py)?;
    let floor = py.import("math")?.getattr("floor")?;
    let add = |value: &Obj<'py>| -> PyResult<()> {
        let index = floor.call1((value.mul(100)?,))?;
        for offset in -2..=2 {
            let i = index.add(offset)?;
            if i.gt(0)? {
                candidates.add(i)?;
            }
        }
        Ok(())
    };
    let current = last.get_item("close")?;
    for (i, left) in points.try_iter()?.enumerate() {
        let left = left?;
        add(&left)?;
        let final_interval = i + 1 == points.len()?;
        let right = if final_interval {
            left.add(builtins.call_method1("max", (1, &current))?)?
        } else {
            points.get_item(i + 1)?
        };
        let width = right.sub(&left)?;
        let x = left.add(width.div(4)?)?;
        let y = left.add(3.into_bound_py_any(py)?.mul(width)?.div(4)?)?;
        for (a, b) in margins(&x)?.into_iter().zip(margins(&y)?) {
            if a.is_none() || b.is_none() {
                continue;
            }
            let difference = b.sub(&a)?;
            let scale = builtins.call_method1("max", (a.abs()?, b.abs()?, 1e-15))?;
            if difference
                .abs()?
                .le(1e-12.into_bound_py_any(py)?.mul(scale)?)?
            {
                continue;
            }
            let root = x.sub(a.mul(y.sub(&x)?)?.div(difference)?)?;
            if root.ge(left.sub(0.01)?)? && (final_interval || root.le(right.add(0.01)?)?) {
                add(&root)?;
            }
        }
    }
    let memo = PyDict::new(py);
    let matches = |i: &Obj<'py>| -> PyResult<Option<bool>> {
        if let Some(v) = memo.get_item(i)? {
            return v.extract();
        }
        let values = margins(&i.div(100)?)?;
        let vote = if i.le(0)? || values.iter().any(|v| v.is_none()) {
            None
        } else {
            let red = condition.get_item("signal")?.eq("reds")?;
            let mut score = 0;
            for v in values {
                score += i32::from(v.gt(0)? == red);
            }
            Some(
                score
                    .into_bound_py_any(py)?
                    .ge(condition.get_item("threshold")?)?,
            )
        };
        memo.set_item(i, vote)?;
        Ok(vote)
    };
    let mut best: Option<(Obj, Obj)> = None;
    for i in candidates.iter() {
        if matches(&i)? != Some(true)
            || (matches(&i.sub(1)?)? != Some(false) && matches(&i.add(1)?)? != Some(false))
        {
            continue;
        }
        let distance = i.div(100)?.sub(&current)?.abs()?;
        if let Some((gap, index)) = &best {
            if !distance.lt(gap)? && !(distance.eq(gap)? && i.lt(index)?) {
                continue;
            }
        }
        best = Some((distance, i));
    }
    match best {
        Some((_, index)) => index.div(100),
        None => Ok(none()),
    }
}
