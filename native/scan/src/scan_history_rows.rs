//! Validate historical pages before extending the calendar or publishing them.
//! Keep original vendor rows and timestamp keys so corrections retain all fields.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyString},
};

fn is_number(py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<bool> {
    if let Ok(value) = value.downcast_exact::<PyFloat>() {
        return Ok(value.value().is_finite());
    }
    if value.is_exact_instance_of::<PyInt>() && value.extract::<i64>().is_ok() {
        return Ok(true);
    }
    if !value.is_instance_of::<PyInt>() && !value.is_instance_of::<PyFloat>() {
        return Ok(false);
    }
    py.import("math")?
        .call_method1("isfinite", (value,))?
        .is_truthy()
}

#[pyfunction]
pub fn scan_page_oldest<'py>(
    py: Python<'py>,
    bars: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let fields = ["time", "open", "high", "low", "close"].map(|s| PyString::intern(py, s));
    // A cache page has ordinary dict rows with integer time keys. Track its minimum
    // while validating so calendar extension does not scan the same page twice.
    let mut simple_page = bars.is_exact_instance_of::<PyList>();
    let mut earliest: Option<(i64, Bound<'py, PyAny>)> = None;
    for item in bars.try_iter()? {
        let row = item?;
        let plain = row.downcast_exact::<PyDict>().ok();
        let integer_time = if simple_page {
            plain
                .map(|d| d.get_item(&fields[0]))
                .transpose()?
                .flatten()
                .and_then(|key| {
                    key.downcast_exact::<PyInt>()
                        .ok()?
                        .extract::<i64>()
                        .ok()
                        .map(|n| (n, key))
                })
        } else {
            None
        };
        let to_check = if let Some((value, key)) = integer_time {
            if earliest
                .as_ref()
                .is_none_or(|(previous, _)| value < *previous)
            {
                earliest = Some((value, key));
            }
            &fields[1..]
        } else {
            simple_page = false;
            &fields[..]
        };
        for key in to_check {
            let valid = if let Some(dict) = plain {
                match dict.get_item(key)? {
                    Some(value) => is_number(py, &value)?,
                    None => false,
                }
            } else {
                // V1 uses get() to check the type, then indexing to read it.
                let value = row.call_method1("get", (key,))?;
                (value.is_instance_of::<PyInt>() || value.is_instance_of::<PyFloat>())
                    && py
                        .import("math")?
                        .call_method1("isfinite", (row.get_item(key)?,))?
                        .is_truthy()?
            };
            if !valid {
                return Err(PyValueError::new_err("行情包含无效数值"));
            }
        }
    }
    if simple_page {
        return earliest
            .map(|(_, key)| key)
            .ok_or_else(|| PyValueError::new_err("min() arg is an empty sequence"));
    }
    let mut oldest: Option<Bound<'py, PyAny>> = None;
    for item in bars.try_iter()? {
        let time = item?.get_item(&fields[0])?;
        if match &oldest {
            None => true,
            Some(prior) => time.lt(prior)?,
        } {
            oldest = Some(time);
        }
    }
    oldest.ok_or_else(|| PyValueError::new_err("min() arg is an empty sequence"))
}

#[pyfunction]
pub fn scan_merge_page<'py>(
    py: Python<'py>,
    native: &Bound<'py, PyDict>,
    bars: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let key = PyString::intern(py, "time");
    for item in bars.try_iter()? {
        let row = item?;
        native.set_item(row.get_item(&key)?, row)?;
    }
    // SQLite normally returns integer timestamps already in chronological order.
    // Corrections at existing keys preserve insertion order. Prepending a history
    // page, floating-point keys and custom numeric types use the original sort.
    let mut previous = None;
    let ordered = native.iter().all(|(key, _)| {
        let Some(time) = key
            .downcast_exact::<PyInt>()
            .ok()
            .and_then(|n| n.extract::<i64>().ok())
        else {
            return false;
        };
        let increasing = previous.is_none_or(|p| p < time);
        previous = Some(time);
        increasing
    });
    if ordered {
        return Ok(native.values());
    }
    let sorted = py.import("builtins")?.call_method1("sorted", (native,))?;
    let out = PyList::empty(py);
    for key in sorted.try_iter()? {
        out.append(native.as_any().get_item(key?)?)?;
    }
    Ok(out)
}
