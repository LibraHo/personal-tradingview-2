//! Public chart/scanner indicator lines. Use the vector kernels for ordinary OHLCV and
//! preserve the original numeric operations for legacy SQLite and custom series values.
use nas_market_indicators::parameters::{BBI, FACTOR, LEGACY_PERIOD, MACD};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyFloat, PyInt, PyList, PyString},
    IntoPyObjectExt,
};
use std::collections::HashSet;
type Obj<'py> = Bound<'py, PyAny>;
type List<'py> = Bound<'py, PyList>;

fn column<'py>(bars: &Obj<'py>, key: &str) -> PyResult<List<'py>> {
    let py = bars.py();
    let key = PyString::intern(py, key);
    if let Ok(rows) = bars.downcast_exact::<PyList>() {
        let mut values = Vec::with_capacity(rows.len());
        for row in rows {
            values.push(row.get_item(&key)?);
        }
        return PyList::new(py, values);
    }
    let out = PyList::empty(py);
    for row in bars.try_iter()? {
        out.append(row?.get_item(&key)?)?;
    }
    Ok(out)
}

fn period<'py>(value: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = value.py();
    let n = py.get_type::<PyInt>().call1((value,))?;
    if n.gt(1)? {
        Ok(n)
    } else {
        1.into_bound_py_any(py)
    }
}

fn line<'py>(
    name: &str,
    values: impl IntoPyObject<'py>,
    py: Python<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    out.set_item(name, values)?;
    Ok(out)
}

pub(super) fn pair<'py>(
    left: &Obj<'py>,
    right: &Obj<'py>,
    mut calculate: impl FnMut(Obj<'py>, Obj<'py>) -> PyResult<Obj<'py>>,
) -> PyResult<List<'py>> {
    let out = PyList::empty(left.py());
    for (x, y) in left.try_iter()?.zip(right.try_iter()?) {
        out.append(calculate(x?, y?)?)?;
    }
    Ok(out)
}

fn averages<'py>(
    app: &Obj<'py>,
    close: &List<'py>,
    params: &Obj<'py>,
    n: &Obj<'py>,
    exponential: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let calc = app.getattr(if exponential { "ema" } else { "sma" })?;
    let periods = if params.contains("periods")? {
        params.get_item("periods")?
    } else if !params.contains("period")? {
        PyList::new(py, [5, 10, 20])?.into_any()
    } else {
        return line("main", calc.call1((close, n))?, py);
    };
    let invalid = || PyValueError::new_err("均线周期须为 1–2000 的整数，最多 12 条");
    if !periods.is_instance_of::<PyList>() || !(1..=12).contains(&periods.len()?) {
        return Err(invalid());
    }
    let mut target = Vec::new();
    let mut seen = HashSet::new();
    for p in periods.try_iter()? {
        let p = p?;
        if !p.is_exact_instance_of::<PyInt>() || p.lt(1)? || p.gt(2000)? {
            return Err(invalid());
        }
        let n = p.extract::<i64>()?;
        if seen.insert(n) {
            target.push(n);
        }
    }
    let out = PyDict::new(py);
    let label = if exponential { "EMA" } else { "MA" };
    for n in target {
        out.set_item(format!("{label}{n}"), calc.call1((close, n))?)?;
    }
    Ok(out)
}

fn bbi<'py>(
    app: &Obj<'py>,
    close: &List<'py>,
    params: &Obj<'py>,
    compensated: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let periods = PyList::empty(py);
    let mut ordinary = true;
    for raw in params
        .call_method1("get", ("periods", PyList::new(py, BBI)?))?
        .try_iter()?
    {
        let n = period(&raw?)?;
        ordinary &= n.lt(1i64 << 53)?;
        periods.append(n)?;
    }
    let fast = app.getattr("_native_bbi")?;
    if !fast.is_none() && ordinary {
        let value = fast.call1((close, &periods, compensated))?;
        if !value.is_none() {
            return line("main", value, py);
        }
    }
    let sma = app.getattr("sma")?;
    let parts = periods
        .iter()
        .map(|n| sma.call1((close, n)))
        .collect::<PyResult<Vec<_>>>()?;
    let out = PyList::empty(py);
    let sum = py.import("builtins")?.getattr("sum")?;
    for i in 0..close.len() {
        let values = PyList::empty(py);
        for part in &parts {
            let value = part.get_item(i)?;
            if value.is_none() {
                break;
            }
            values.append(value)?;
        }
        if values.len() == parts.len() {
            out.append(sum.call1((values,))?.div(parts.len())?)?;
        } else {
            out.append(py.None())?;
        }
    }
    line("main", out, py)
}

fn macd<'py>(app: &Obj<'py>, close: &List<'py>, params: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let get = |key: &str, default: u16| period(&params.call_method1("get", (key, default))?);
    let (fast, slow, signal) = (
        get("fast", MACD[0])?,
        get("slow", MACD[1])?,
        get("signal", MACD[2])?,
    );
    let native = app.getattr("native_macd")?;
    if !native.is_none() && fast.lt(1i64 << 53)? && slow.lt(1i64 << 53)? && signal.lt(1i64 << 53)? {
        let out = native.call1((close, &fast, &slow, &signal))?;
        if !out.is_none() {
            return Ok(out.downcast_into()?);
        }
    }
    let ema = app.getattr("ema")?;
    let a = ema.call1((close, fast))?;
    let b = ema.call1((close, slow))?;
    let dif = pair(&a, &b, |x, y| x.sub(y))?;
    let dea = ema.call1((&dif, signal))?;
    let hist = pair(&dif, &dea, |x, y| x.sub(y))?;
    let out = line("macd", dif, app.py())?;
    out.set_item("signal", dea)?;
    out.set_item("hist", hist)?;
    Ok(out)
}

fn rsi<'py>(app: &Obj<'py>, close: &List<'py>, n: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let fast = app.getattr("native_rsi")?;
    if !fast.is_none() && n.lt(1i64 << 53)? {
        let out = fast.call1((close, n))?;
        if !out.is_none() {
            return line("main", out, py);
        }
    }
    let zero = 0.into_bound_py_any(py)?;
    let gains = PyList::new(py, [&zero])?;
    let losses = PyList::new(py, [&zero])?;
    for (series, invert) in [(&gains, false), (&losses, true)] {
        for i in 1..close.len() {
            let a = close.get_item(i)?;
            let b = close.get_item(i - 1)?;
            let diff = if invert { b.sub(a)? } else { a.sub(b)? };
            series.append(if zero.gt(&diff)? { zero.clone() } else { diff })?;
        }
    }
    let ema = app.getattr("ema")?;
    let g = ema.call1((gains, n))?;
    let l = ema.call1((losses, n))?;
    let hundred = 100.into_bound_py_any(py)?;
    let one = 1.into_bound_py_any(py)?;
    let out = pair(&g, &l, |x, y| {
        if y.eq(0)? {
            Ok(hundred.clone())
        } else {
            hundred.sub(hundred.div(one.add(x.div(y)?)?)?)
        }
    })?;
    line("main", out, py)
}

fn bollinger<'py>(
    app: &Obj<'py>,
    close: &List<'py>,
    n: &Obj<'py>,
    params: &Obj<'py>,
    compensated: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let native = app.getattr("_native_bollinger")?;
    if !native.is_none() && n.lt(1i64 << 53)? {
        let scale = params.call_method1("get", ("stddev", FACTOR))?;
        if scale.is_exact_instance_of::<PyFloat>() || scale.is_exact_instance_of::<PyInt>() {
            let value = native.call1((close, n, scale.extract::<f64>()?, compensated))?;
            if !value.is_none() {
                return Ok(value.downcast_into()?);
            }
        }
    }
    let mid = app.call_method1("sma", (close, n))?;
    let scale = py
        .get_type::<PyFloat>()
        .call1((params.call_method1("get", ("stddev", FACTOR))?,))?;
    let window = n.extract::<usize>().unwrap_or(usize::MAX);
    let sum = py.import("builtins")?.getattr("sum")?;
    let sqrt = py.import("math")?.getattr("sqrt")?;
    let deviations = PyList::empty(py);
    for i in 0..close.len() {
        if i + 1 < window {
            deviations.append(py.None())?;
            continue;
        }
        let m = mid.get_item(i)?;
        let squares = PyList::empty(py);
        for value in close.get_slice(i + 1 - window, i + 1).iter() {
            squares.append(value.sub(&m)?.pow(2, py.None())?)?;
        }
        deviations.append(sqrt.call1((sum.call1((squares,))?.div(n)?,))?)?;
    }
    let out = line("mid", &mid, py)?;
    for (key, upper) in [("upper", true), ("lower", false)] {
        out.set_item(
            key,
            pair(&mid, &deviations, |m, d| {
                if m.is_none() {
                    return Ok(m);
                }
                let distance = scale.mul(d)?;
                if upper {
                    m.add(distance)
                } else {
                    m.sub(distance)
                }
            })?,
        )?;
    }
    Ok(out)
}

fn directional<'py>(
    app: &Obj<'py>,
    bars: &Obj<'py>,
    close: &List<'py>,
    high: &List<'py>,
    low: &List<'py>,
    n: &Obj<'py>,
    params: &Obj<'py>,
    dmi: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let factor = || {
        py.get_type::<PyFloat>()
            .call1((params.call_method1("get", ("multiplier", FACTOR))?,))
    };
    let native = app.getattr("native_directional")?;
    if bars.is_exact_instance_of::<PyList>() && !native.is_none() && n.lt(1i64 << 53)? {
        let multiplier = if dmi { 0. } else { factor()?.extract()? };
        let out = native.call1((bars, dmi, n, multiplier))?;
        if !out.is_none() {
            return Ok(out.downcast_into()?);
        }
    }
    let range = PyList::empty(py);
    if bars.is_truthy()? {
        range.append(high.get_item(0)?.sub(low.get_item(0)?)?)?;
    }
    let plus = PyList::new(py, [0])?;
    let minus = PyList::new(py, [0])?;
    let zero = 0.into_bound_py_any(py)?;
    let max = py.import("builtins")?.getattr("max")?;
    for i in 1..bars.len()? {
        let h = high.get_item(i)?;
        let l = low.get_item(i)?;
        let prev = close.get_item(i - 1)?;
        range.append(max.call1((h.sub(&l)?, h.sub(&prev)?.abs()?, l.sub(prev)?.abs()?))?)?;
        let up = h.sub(high.get_item(i - 1)?)?;
        let down = low.get_item(i - 1)?.sub(l)?;
        plus.append(if up.gt(&down)? && up.gt(0)? {
            &up
        } else {
            &zero
        })?;
        minus.append(if down.gt(&up)? && down.gt(0)? {
            &down
        } else {
            &zero
        })?;
    }
    let ema = app.getattr("ema")?;
    let atr = ema.call1((range, n))?;
    if !dmi {
        let scale = factor()?;
        let out = line("main", &atr, py)?;
        out.set_item("stop_long", pair(close, &atr, |c, a| c.sub(scale.mul(a)?))?)?;
        out.set_item(
            "stop_short",
            pair(close, &atr, |c, a| c.add(scale.mul(a)?))?,
        )?;
        return Ok(out);
    }
    let p = ema.call1((plus, n))?;
    let m = ema.call1((minus, n))?;
    let hundred = 100.into_bound_py_any(py)?;
    let index = |x: Obj<'py>, a: Obj<'py>| {
        if a.is_truthy()? {
            hundred.mul(x)?.div(a)
        } else {
            Ok(zero.clone())
        }
    };
    let pdi = pair(&p, &atr, index)?;
    let mdi = pair(&m, &atr, index)?;
    let dx = pair(&pdi, &mdi, |x, y| {
        if x.add(&y)?.is_truthy()? {
            hundred.mul(x.sub(&y)?.abs()?)?.div(x.add(y)?)
        } else {
            Ok(zero.clone())
        }
    })?;
    let out = line("plus_di", pdi, py)?;
    out.set_item("minus_di", mdi)?;
    out.set_item("adx", ema.call1((dx, n))?)?;
    Ok(out)
}

fn vwap<'py>(app: &Obj<'py>, bars: &Obj<'py>, reset: &str) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let field = if reset == "day" {
        "trade_date"
    } else {
        "session_date"
    };
    let native = app.getattr("_native_vwap")?;
    if let Ok(rows) = bars.downcast_exact::<PyList>() {
        if !native.is_none() && rows.iter().all(|r| r.is_exact_instance_of::<PyDict>()) {
            let mut resets = vec![0; rows.len()];
            let mut ordinary = true;
            if reset != "never" {
                let mut previous = py.None().into_bound(py);
                for (i, row) in rows.iter().enumerate() {
                    let key = row.call_method1("get", (field,))?;
                    if !key.is_none() && !key.is_exact_instance_of::<PyString>() {
                        ordinary = false;
                        break;
                    }
                    resets[i] = key.ne(&previous)? as u8;
                    previous = key;
                }
            }
            if ordinary {
                let out = native.call1((rows, PyBytes::new(py, &resets)))?;
                if !out.is_none() {
                    return line("main", out, py);
                }
            }
        }
    }
    let out = PyList::empty(py);
    let zero = 0.into_bound_py_any(py)?;
    let (mut pv, mut volume) = (zero.clone(), zero.clone());
    let mut previous = py.None().into_bound(py);
    for row in bars.try_iter()? {
        let row = row?;
        let key = row.call_method1("get", (field,))?;
        if reset != "never" && key.ne(&previous)? {
            pv = zero.clone();
            volume = zero.clone();
        }
        previous = key;
        let price = row
            .get_item("high")?
            .add(row.get_item("low")?)?
            .add(row.get_item("close")?)?
            .div(3)?;
        pv = pv.add(price.mul(row.get_item("volume")?)?)?;
        volume = volume.add(row.get_item("volume")?)?;
        out.append(if volume.is_truthy()? {
            pv.div(&volume)?
        } else {
            py.None().into_bound(py)
        })?;
    }
    line("main", out, py)
}

fn basic_indicator<'py>(
    app: &Obj<'py>,
    bars: &Obj<'py>,
    name: &str,
    params: &Obj<'py>,
    reset: &str,
    compensated: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let close = column(bars, "close")?;
    let high = column(bars, "high")?;
    let low = column(bars, "low")?;
    let volume = column(bars, "volume")?;
    let n = period(&params.call_method1("get", ("period", LEGACY_PERIOD))?)?;
    match name {
        "EMA" | "SMA" => averages(app, &close, params, &n, name == "EMA"),
        "BBI" => bbi(app, &close, params, compensated),
        "MACD" => macd(app, &close, params),
        "RSI" => rsi(app, &close, &n),
        "BOLL" => bollinger(app, &close, &n, params, compensated),
        "ATR" | "DMI" => directional(app, bars, &close, &high, &low, &n, params, name == "DMI"),
        "VWAP" => vwap(app, bars, reset),
        "VOLUME" => {
            let out = line("volume", &volume, app.py())?;
            out.set_item("average", app.call_method1("sma", (volume, n))?)?;
            Ok(out)
        }
        _ => Err(PyValueError::new_err(format!(
            "Unsupported indicator: {name}"
        ))),
    }
}

#[pyfunction]
pub fn indicator_calculate<'py>(
    py: Python<'py>,
    app: &Obj<'py>,
    bars: &Obj<'py>,
    name: &Obj<'py>,
    params: &Obj<'py>,
    reset: &Obj<'py>,
    compensated: bool,
) -> PyResult<Obj<'py>> {
    if !params.is_none() && !params.is_instance_of::<PyDict>() {
        return Err(PyValueError::new_err("指标参数须为对象"));
    }
    let p = if params.is_truthy()? {
        params.clone()
    } else {
        PyDict::new(py).into_any()
    };
    let spec = app
        .getattr("INPUTS")?
        .call_method1("get", (name, PyDict::new(py)))?;
    let inputs = PyList::empty(py);
    for field in spec
        .call_method1("get", ("fields", pyo3::types::PyTuple::empty(py)))?
        .try_iter()?
    {
        let field = field?;
        // TDX graphs represent missing turnover as a gap in the affected lines.
        if field.ne("turnover")? {
            inputs.append(field)?;
        }
    }
    app.call_method1("check_inputs", (bars, name, inputs))?;
    for provider in ["calculate_tdx", "calculate_advanced", "calculate_extra"] {
        let lines = app.call_method1(provider, (bars, name, &p))?;
        if !lines.is_none() {
            return Ok(lines);
        }
    }
    let reset = if name.eq("VWAP")? && reset.eq("never")? {
        "never"
    } else if name.eq("VWAP")? && reset.eq("day")? {
        "day"
    } else {
        "session"
    };
    Ok(basic_indicator(app, bars, &name.str()?.to_cow()?, &p, reset, compensated)?.into_any())
}
