use nas_market_trading::scopes;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PyString},
};

#[pyfunction]
pub fn allowed_scopes() -> Vec<&'static str> {
    scopes::ALLOWED.to_vec()
}

#[pyfunction]
pub fn api_scope(method: &str, path: &str, review: bool) -> &'static str {
    scopes::required(method, path, review)
}

#[pyfunction]
pub fn issue_scoped_token<'py>(
    permissions: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyDict>, String)> {
    let py = permissions.py();
    let invalid = || PyValueError::new_err("权限无效");
    if !permissions.is_instance_of::<PyList>() || !permissions.is_truthy()? {
        return Err(invalid());
    }
    let unique = PyDict::new(py);
    for value in permissions.try_iter()? {
        let value = value?;
        if !value.is_instance_of::<PyString>() {
            return Err(invalid());
        }
        let name = value
            .extract::<String>()
            .ok()
            .filter(|s| scopes::ALLOWED.contains(&s.as_str()))
            .ok_or_else(invalid)?;
        unique.set_item(name, py.None())?;
    }
    let (ident, token, digest) = scopes::issue()?;
    let out = PyDict::new(py);
    out.set_item("id", ident)?;
    out.set_item("token", token)?;
    out.set_item("scopes", unique.keys())?;
    Ok((out, digest))
}

#[pyfunction]
pub fn api_inventory<'py>(schemas: &Bound<'py, PyDict>) -> PyResult<Bound<'py, PyList>> {
    let py = schemas.py();
    let out = PyList::empty(py);
    for (source, schema) in schemas.iter() {
        let origin = source.extract::<String>()?;
        let paths = schema.call_method1("get", ("paths", PyDict::new(py)))?;
        for entry in paths.call_method0("items")?.try_iter()? {
            let entry = entry?;
            let path = entry.get_item(0)?.extract::<String>()?;
            if !path.starts_with("/api/") && path != "/health" {
                continue;
            }
            for op in entry.get_item(1)?.call_method0("items")?.try_iter()? {
                let op = op?;
                let method = op.get_item(0)?.extract::<String>()?;
                let Some((category, auth)) = scopes::inventory(&origin, &path, &method) else {
                    continue;
                };
                let operation = op.get_item(1)?;
                let row = PyDict::new(py);
                row.set_item("source", &source)?;
                row.set_item("path", &path)?;
                row.set_item("method", method.to_ascii_uppercase())?;
                row.set_item("category", category)?;
                row.set_item("auth", auth)?;
                row.set_item("summary", operation.call_method1("get", ("summary", ""))?)?;
                row.set_item(
                    "description",
                    operation.call_method1("get", ("description", ""))?,
                )?;
                row.set_item("operation", operation)?;
                out.append(row)?;
            }
        }
    }
    Ok(out)
}
