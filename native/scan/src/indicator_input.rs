//! Validate provider/adjustment contracts and handle numeric types outside the vector kernels.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyTuple},
    IntoPyObjectExt,
};

#[pyfunction]
pub fn indicator_inputs(
    py: Python<'_>,
    spec: &Bound<'_, PyAny>,
    bars: &Bound<'_, PyAny>,
    name: &str,
    fields: &Bound<'_, PyAny>,
    labels: &Bound<'_, PyAny>,
    adjustments: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let providers = spec.call_method1("get", ("providers",))?;
    if providers.is_truthy()? {
        for bar in bars.try_iter()? {
            if !providers.contains(bar?.call_method1("get", ("provider",))?)? {
                let names =
                    pyo3::types::PyString::new(py, "、").call_method1("join", (providers,))?;
                return Err(PyValueError::new_err(format!("{name} 需要行情源 {names}")));
            }
        }
    }
    let basis = spec.call_method1("get", ("adjustment",))?;
    if basis.is_truthy()? {
        for bar in bars.try_iter()? {
            if !bar?
                .call_method1("get", ("adjustment", "none"))?
                .eq(&basis)?
            {
                return Err(PyValueError::new_err(format!(
                    "{name} 需要{}价格",
                    adjustments.get_item(basis)?
                )));
            }
        }
    }
    let fields = if fields.is_none() {
        spec.call_method1("get", ("fields", PyTuple::empty(py)))?
    } else {
        fields.clone()
    };
    for field in fields.try_iter()? {
        let field = field?;
        let top = field.eq("volume")? || field.eq("turnover")?;
        let mut missing = 0;
        for bar in bars.try_iter()? {
            let row = bar?;
            let source = if top {
                row
            } else {
                row.call_method1("get", ("fields", PyDict::new(py)))?
            };
            let v = if let Ok(dict) = source.downcast_exact::<PyDict>() {
                dict.get_item(&field)?
                    .unwrap_or_else(|| py.None().into_bound(py))
            } else {
                source.call_method1("get", (&field,))?
            };
            if !(v.is_instance_of::<PyInt>() || v.is_instance_of::<PyFloat>())
                || !v.extract::<f64>()?.is_finite()
            {
                missing += 1;
            }
        }
        if missing != 0 {
            let label = labels.call_method1("get", (&field, &field))?;
            return Err(PyValueError::new_err(format!(
                "{name} 所需的{label}缺失，影响 {missing} 根 K 线"
            )));
        }
    }
    Ok(())
}

/// Volume is frequently stored as an integer. Keep the rolling sum exact, even above
/// the range of binary64. For large sums use CPython's correctly rounded integer division.
fn integer_average<'py>(
    rows: &Bound<'py, PyList>,
    window: usize,
) -> PyResult<Option<Bound<'py, PyList>>> {
    let py = rows.py();
    let mut samples = Vec::with_capacity(rows.len());
    for value in rows {
        if value.is_none() {
            samples.push(None);
        } else if value.is_exact_instance_of::<PyInt>() {
            match value.extract::<i64>() {
                Ok(number) => samples.push(Some(number)),
                Err(_) => return Ok(None),
            }
        } else {
            return Ok(None);
        }
    }
    let out = PyList::empty(py);
    let mut sum = 0i128;
    let mut missing = 0;
    for (i, value) in samples.iter().enumerate() {
        if let Some(x) = value {
            sum += i128::from(*x)
        } else {
            missing += 1
        }
        if i >= window {
            if let Some(x) = samples[i - window] {
                sum -= i128::from(x)
            } else {
                missing -= 1
            }
        }
        if i + 1 < window || missing != 0 {
            out.append(py.None())?;
        } else if sum.unsigned_abs() <= 1u128 << 53 && (window as u128) <= 1u128 << 53 {
            out.append(sum as f64 / window as f64)?;
        } else {
            out.append(sum.into_bound_py_any(py)?.div(window)?)?;
        }
    }
    Ok(Some(out))
}

#[pyfunction]
pub fn indicator_sma<'py>(
    py: Python<'py>,
    values: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    fast: &Bound<'py, PyAny>,
    compensated: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let size = values.len()?;
    if !fast.is_none()
        && values.is_exact_instance_of::<PyList>()
        && period.is_exact_instance_of::<PyInt>()
        && period.gt(0)?
        && period.le(size)?
    {
        let result = fast.call1((values, period, compensated))?;
        if !result.is_none() {
            return Ok(result);
        }
    }
    if let (Ok(rows), Ok(n)) = (
        values.downcast_exact::<PyList>(),
        period.downcast_exact::<PyInt>(),
    ) {
        if let Ok(window) = n.extract::<usize>() {
            if window > 0 && window <= size {
                if let Some(out) = integer_average(rows, window)? {
                    return Ok(out.into_any());
                }
            }
        }
    }
    let out = PyList::new(py, [py.None()])?.as_sequence().repeat(size)?;
    let builtin = py.import("builtins")?;
    let sum = builtin.getattr("sum")?;
    let slice = builtin.getattr("slice")?;
    for i in builtin
        .call_method1("range", (period.sub(1)?, size))?
        .try_iter()?
    {
        let i = i?;
        let part = values.get_item(slice.call1((i.sub(period)?.add(1)?, i.add(1)?))?)?;
        let mut complete = true;
        for v in part.try_iter()? {
            if v?.is_none() {
                complete = false;
                break;
            }
        }
        if complete {
            out.as_any()
                .set_item(&i, sum.call1((part,))?.div(period)?)?
        }
    }
    Ok(out.into_any())
}

#[pyfunction]
pub fn indicator_ema<'py>(
    py: Python<'py>,
    values: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    smooth: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let fast = smooth.call1((values, period, "weighted"))?;
    if !fast.is_none() {
        return Ok(fast);
    }
    let alpha = 2.into_bound_py_any(py)?.div(period.add(1)?)?;
    let one = 1.into_bound_py_any(py)?;
    let out = PyList::empty(py);
    let mut previous = py.None().into_bound(py);
    for v in values.try_iter()? {
        let v = v?;
        if v.is_none() {
            out.append(py.None())?;
            continue;
        }
        previous = if previous.is_none() {
            v
        } else {
            alpha.mul(v)?.add(one.sub(&alpha)?.mul(previous)?)?
        };
        out.append(&previous)?;
    }
    Ok(out.into_any())
}
