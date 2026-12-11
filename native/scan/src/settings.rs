use crate::history::bind_sqlite;
use nas_market_history::Value;
use pyo3::{
    exceptions::PyOSError,
    prelude::*,
    types::{PyBool, PyBytes, PyDict, PyFloat, PyInt, PySet},
    IntoPyObjectExt,
};
use std::path::PathBuf;

// Settings and the ASGI adapter share the SQLite library used elsewhere in the process.
#[pyfunction]
#[pyo3(signature=(database, key, payload=None, initialize=false))]
pub fn setting<'py>(
    py: Python<'py>,
    database: PathBuf,
    key: &str,
    payload: Option<&str>,
    initialize: bool,
) -> PyResult<Py<PyAny>> {
    bind_sqlite(py)?;
    let found = py
        .allow_threads(|| match payload {
            Some(json) => nas_market_settings::save(&database, key, json, initialize),
            None => nas_market_settings::read(&database, key),
        })
        .map_err(|e| PyOSError::new_err(e.to_string()))?;
    cell(py, found)
}

pub(crate) fn cell(py: Python<'_>, found: Option<Value>) -> PyResult<Py<PyAny>> {
    match found {
        None | Some(Value::Null) => Ok(py.None()),
        Some(Value::Text(s)) => s.into_py_any(py),
        Some(Value::Blob(b)) => Ok(PyBytes::new(py, &b).unbind().into_any()),
        Some(Value::Integer(i)) => i.into_py_any(py),
        Some(Value::Real(x)) => x.into_py_any(py),
    }
}

#[pyfunction]
pub fn drawing_workspace(
    py: Python<'_>,
    database: PathBuf,
    write: bool,
    edit: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<Py<PyAny>> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        nas_market_settings::workspace(&database, write, |workspace, revision| {
            Python::with_gil(|py| {
                edit.call1(py, (cell(py, workspace)?, cell(py, revision)?))?
                    .extract::<(Py<PyAny>, Option<(String, String)>)>(py)
            })
        })
    })
    .map_err(|e| crate::history_write::sqlite_error(error, e))?
}

pub(crate) fn http_error(py: Python<'_>, code: u16, detail: Option<&str>) -> PyErr {
    let exception = py
        .import("fastapi")
        .and_then(|m| m.getattr("HTTPException"))
        .and_then(|kind| kind.call1((code, detail)));
    match exception {
        Ok(value) => PyErr::from_value(value),
        Err(error) => error,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Workspace,
    Theme,
    Templates,
    Depth,
}
fn key_kind(py: Python<'_>, key: &str) -> PyResult<Key> {
    match key {
        "workspace" => Ok(Key::Workspace),
        "theme" => Ok(Key::Theme),
        "templates" => Ok(Key::Templates),
        _ => {
            if let Some(symbol) = key.strip_prefix("depth-US.") {
                let letters = symbol.as_bytes();
                if (1..=12).contains(&letters.len())
                    && letters[0].is_ascii_uppercase()
                    && letters
                        .iter()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'.')
                {
                    return Ok(Key::Depth);
                }
            }
            Err(http_error(py, 404, None))
        }
    }
}

#[pyfunction]
pub fn get_public_setting<'py>(
    py: Python<'py>,
    database: PathBuf,
    key: &str,
    drawings_only: bool,
    since: &Bound<'py, PyAny>,
    workspace: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let kind = key_kind(py, key)?;
    if kind == Key::Workspace {
        return workspace.call_method1("get", (drawings_only, since));
    }
    let stored = setting(py, database, key, None, false)?.into_bound(py);
    let value = if !stored.is_none() {
        py.import("json")?.call_method1("loads", (stored,))?
    } else if kind == Key::Theme {
        py.None().into_bound(py)
    } else {
        PyDict::new(py).into_any()
    };
    let result = PyDict::new(py);
    result.set_item("value", value)?;
    if kind == Key::Theme {
        let headers = PyDict::new(py);
        headers.set_item("Cache-Control", "no-store")?;
        let kwargs = PyDict::new(py);
        kwargs.set_item("headers", headers)?;
        return py
            .import("fastapi.responses")?
            .getattr("JSONResponse")?
            .call((result,), Some(&kwargs));
    }
    Ok(result.into_any())
}

fn depth_preferences<'py>(
    py: Python<'py>,
    value: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let format_error = || http_error(py, 400, Some("盘口设置格式不正确"));
    let dict = value.downcast::<PyDict>().map_err(|_| format_error())?;
    for field in ["enabled", "cached"] {
        if !dict
            .get_item(field)?
            .is_some_and(|v| v.is_instance_of::<PyBool>())
        {
            return Err(format_error());
        }
    }
    for field in ["amount", "qty"] {
        let value = dict.call_method1("get", (field,))?;
        if value.is_instance_of::<PyBool>()
            || !(value.is_instance_of::<PyInt>() || value.is_instance_of::<PyFloat>())
            || !(0.0..=1e12).contains(&value.extract::<f64>()?)
        {
            return Err(http_error(py, 400, Some("盘口金额和股数须为有效非负数")));
        }
    }
    let count = dict.call_method1("get", ("count",))?;
    if count.is_instance_of::<PyBool>() || !PySet::new(py, [1, 2, 3, 5, 8])?.contains(&count)? {
        return Err(http_error(py, 400, Some("盘口每边条数不正确")));
    }
    let result = PyDict::new(py);
    for field in ["enabled", "cached", "amount", "qty", "count"] {
        result.set_item(field, value.get_item(field)?)?;
    }
    Ok(result)
}

#[pyfunction]
pub fn put_public_setting<'py>(
    py: Python<'py>,
    database: PathBuf,
    key: &str,
    request: &Bound<'py, PyAny>,
    workspace: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let kind = key_kind(py, key)?;
    let mut value = request.getattr("value")?;
    let result = PyDict::new(py);
    match kind {
        Key::Workspace => {
            if !value.is_instance_of::<PyDict>() {
                return Err(http_error(py, 422, Some("工作区应为对象")));
            }
            return workspace.call_method1(
                "save_browser",
                (value, request.getattr("drawing_revision")?),
            );
        }
        Key::Theme if !value.eq("dark")? && !value.eq("light")? => {
            return Err(http_error(py, 422, Some("主题须为 dark 或 light")));
        }
        Key::Depth => {
            value = depth_preferences(py, &value)?.into_any();
            request.setattr("value", &value)?;
        }
        _ => {}
    }
    let json = py.import("json")?;
    let payload = json.call_method1("dumps", (value,))?.extract::<String>()?;
    // The standard encoder uses ASCII escapes, so bytes also count V1's characters.
    if payload.len() > 100_000 {
        return Err(http_error(py, 413, Some("设置过大")));
    }
    let initialize = kind == Key::Theme && request.getattr("initialize")?.is_truthy()?;
    let stored = setting(py, database, key, Some(&payload), initialize)?;
    if kind == Key::Theme {
        result.set_item("value", json.call_method1("loads", (stored,))?)?;
    } else {
        result.set_item("ok", true)?;
    }
    Ok(result.into_any())
}
