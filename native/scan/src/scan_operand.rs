//! Project a scanner operand into an aligned series, including indicator warm-up and lag.
use nas_market_indicators::parameters::MACD;
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList},
    IntoPyObjectExt,
};

fn scaled<'py>(
    value: &Bound<'py, PyAny>,
    scale: &Bound<'py, PyAny>,
    identity: bool,
) -> PyResult<Bound<'py, PyAny>> {
    if !value.is_none() && value.extract::<f64>()?.is_finite() {
        if identity
            && (value.is_exact_instance_of::<PyInt>() || value.is_exact_instance_of::<PyFloat>())
        {
            return Ok(value.clone());
        }
        return value.mul(scale);
    }
    Ok(value.py().None().into_bound(value.py()))
}

#[pyfunction]
pub fn scan_operand<'py>(
    py: Python<'py>,
    bars: &Bound<'py, PyAny>,
    operand: &Bound<'py, PyAny>,
    bindings: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    series_from(py,bars,operand,bindings,0,"",false)
}

pub(super) fn series_from<'py>(
    py: Python<'py>,
    bars: &Bound<'py, PyAny>,
    operand: &Bound<'py, PyAny>,
    bindings: &Bound<'py, PyAny>,
    start: usize,
    period: &str,
    us: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let name = operand.get_item("name")?;
    let line = operand.call_method1("get", ("line",))?;
    let defaults = bindings.getattr("DEFAULT_PERIODS")?;
    let params = PyDict::new(py);
    let has_period = defaults.contains(&name)?;
    if has_period {
        params.set_item("period", defaults.get_item(&name)?)?;
    }
    // Python's ** expansion accepts mappings, including custom parameter maps.
    let extra = operand.call_method1("get", ("params", PyDict::new(py)))?;
    for key in extra.call_method0("keys")?.try_iter()? {
        let key = key?;
        params.set_item(&key, extra.get_item(&key)?)?;
    }
    let check = bindings.getattr("check_inputs")?;
    let price = name.eq("PRICE")?;
    if price && line.eq("volume")? {
        check.call1((bars, &name, PyList::new(py, ["volume"])?))?;
    } else {
        check.call1((bars, &name))?;
    }
    let macd = name.eq("MACD")?;
    let structure = macd && bindings.getattr("STRUCTURE_LINES")?.contains(&line)?;
    let divergence = macd && !structure && bindings.getattr("DIVERGENCE_LINES")?.contains(&line)?;
    let scale = operand.call_method1("get", ("scale", 1))?;
    let identity = scale.is_exact_instance_of::<PyInt>() && scale.eq(1)?;
    let offset = operand.call_method1("get", ("offset", 0))?;
    if name.eq("NUMBER")? {
        let value = operand.get_item("value")?;
        let length = bars.len()?;
        // Native scalar operands are immutable. Compute the repeated product once.
        if value.is_exact_instance_of::<PyInt>() || value.is_exact_instance_of::<PyFloat>() {
            if (scale.is_exact_instance_of::<PyInt>() || scale.is_exact_instance_of::<PyFloat>())
                && offset.is_exact_instance_of::<PyInt>()
            {
                if let Ok(lag) = offset.extract::<usize>() {
                    let gap = lag.min(length);
                    let empty = PyList::new(py, [py.None()])?.as_sequence().repeat(gap)?;
                    if length == 0 {
                        return Ok(empty.into_any());
                    }
                    let tail = PyList::new(py, [scaled(&value, &scale, identity)?])?
                        .as_sequence()
                        .repeat(length - gap)?;
                    return Ok(empty.concat(&tail)?.into_any());
                }
            }
        }
    }
    let result = if name.eq("TREND")? {
        let mut times=Vec::with_capacity(bars.len()?);
        for row in bars.try_iter()? {times.push(row?.get_item("time")?.extract::<f64>()?);}
        let arg=|k:&str| params.as_any().get_item(k)?.extract::<f64>();
        let points = [arg("time1")?,arg("price1")?,arg("time2")?,arg("price2")?];
        // The second anchor may be on an unfinished bar excluded from a close-only scan.
        if times.last().is_some_and(|&last| last < points[2]) {
            PyList::new(py, (0..times.len()).map(|_| py.None()))?.into_any()
        } else {
            let line = nas_market_indicators::trend::Trend::project(&times,points)
                .ok_or_else(||pyo3::exceptions::PyValueError::new_err("趋势线锚点超出行情范围，请补齐历史或调整锚点"))?;
            PyList::new(py,(0..times.len()).map(|i|line.at(i)))?.into_any()
        }
    } else if name.eq("CHANLUN")? {
        PyList::new(py, crate::chan_report::scan_series(bars, &line.extract::<String>()?,start,period,us)?)?.into_any()
    } else if price {
        let values = PyList::empty(py);
        for row in bars.try_iter()? {
            values.append(row?.get_item(&line)?)?;
        }
        values.into_any()
    } else if name.eq("NUMBER")? {
        PyList::new(py, [operand.get_item("value")?])?
            .as_sequence()
            .repeat(bars.len()?)?
            .into_any()
    } else {
        let values = bindings
            .getattr("calculate")?
            .call1((bars, &name, &params))?;
        if structure {
            bindings
                .getattr("structure_lines")?
                .call1((bars, values.get_item("macd")?, values.get_item("hist")?))?
                .get_item(&line)?
        } else if divergence {
            bindings
                .getattr("divergence_lines")?
                .call1((bars, values.get_item("macd")?))?
                .get_item(&line)?
        } else if name.eq("SIXPULSE")? && (line.eq("REDS")? || line.eq("GREENS")?) {
            let out = PyList::empty(py);
            let green = line.eq("GREENS")?;
            let six = 6.into_bound_py_any(py)?;
            for item in values.get_item("SCORE")?.try_iter()? {
                let item = item?;
                out.append(if !item.is_none() && green {
                    six.sub(item)?
                } else {
                    item
                })?;
            }
            out.into_any()
        } else {
            values.get_item(&line)?
        }
    };
    let int = py.get_type::<PyInt>();
    let mut warmup = if has_period {
        int.call1((params.call_method1("get", ("period", 1))?,))?
    } else {
        1.into_bound_py_any(py)?
    };
    if macd && !structure && !divergence {
        warmup = int
            .call1((params.call_method1("get", ("slow", MACD[1]))?,))?
            .add(int.call1((params.call_method1("get", ("signal", MACD[2]))?,))?)?;
    }
    if name.eq("DMI")? {
        warmup = warmup.mul(2)?;
    }
    let first = warmup.sub(1)?;
    let values = PyList::empty(py);
    let start = first.extract::<isize>().ok();
    for (i, value) in result.try_iter()?.enumerate() {
        let value = value?;
        let warmed = match start {
            Some(n) => n <= i as isize,
            None => first.le(i)?,
        };
        if warmed {
            values.append(scaled(&value, &scale, identity)?)?;
        } else {
            values.append(py.None())?;
        }
    }
    if offset.is_exact_instance_of::<PyInt>() {
        if let Ok(lag) = offset.extract::<usize>() {
            if lag == 0 {
                return Ok(values.into_any());
            }
            let gap = lag.min(values.len());
            let empty = PyList::new(py, [py.None()])?.as_sequence().repeat(gap)?;
            let tail = values.get_slice(0, values.len() - gap);
            return Ok(empty.concat(tail.as_sequence())?.into_any());
        }
    }
    let shifted = PyList::empty(py);
    for i in 0..values.len() {
        let i = i.into_bound_py_any(py)?;
        shifted.append(if i.ge(&offset)? {
            values.as_any().get_item(i.sub(&offset)?)?
        } else {
            py.None().into_bound(py)
        })?;
    }
    Ok(shifted.into_any())
}
