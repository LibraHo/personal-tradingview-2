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

/// Use the caller's connection so existing transactions, test stores and SQLite URI settings apply.
fn database<'py, T>(
    factory: &Bound<'py, PyAny>,
    use_db: impl FnOnce(&Bound<'py, PyAny>) -> PyResult<T>,
) -> PyResult<T> {
    let py = factory.py();
    let manager = factory.call0()?;
    let connection = manager.call_method0("__enter__")?;
    let result = use_db(&connection);
    match &result {
        Ok(_) => {
            manager.call_method1("__exit__", (py.None(), py.None(), py.None()))?;
        }
        Err(e) => {
            manager.call_method1("__exit__", (e.get_type(py), e.value(py), e.traceback(py)))?;
        }
    }
    result
}

fn bearer_error(py: Python<'_>, message: &str) -> PyErr {
    let make = || -> PyResult<_> {
        let headers = PyDict::new(py);
        headers.set_item("WWW-Authenticate", "Bearer")?;
        let args = PyDict::new(py);
        args.set_item("headers", headers)?;
        py.import("fastapi")?
            .getattr("HTTPException")?
            .call((401, message), Some(&args))
    };
    match make() {
        Ok(e) => PyErr::from_value(e),
        Err(e) => e,
    }
}

#[pyfunction]
pub fn scoped_token_read<'py>(
    factory: &Bound<'py, PyAny>,
    credential: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = factory.py();
    if !credential.is_truthy()? {
        return Err(bearer_error(py, "需要 Bearer API token"));
    }
    let token = credential.getattr("credentials")?.extract::<String>()?;
    let digest = nas_market_trading::gateway::owner(&token);
    let row = database(factory, |db| {
        db.call_method1(
            "execute",
            (
                "SELECT scopes FROM scan_tokens WHERE digest=? AND revoked=0",
                (digest,),
            ),
        )?
        .call_method0("fetchone")
    })?;
    if !row.is_truthy()? {
        return Err(bearer_error(py, "Token 无效或已撤销"));
    }
    py.import("json")?
        .call_method1("loads", (row.get_item(0)?,))
}

#[pyfunction]
pub fn scoped_token_issue<'py>(
    factory: &Bound<'py, PyAny>,
    name: &Bound<'py, PyAny>,
    scopes: &Bound<'py, PyAny>,
    dump: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let (response, digest) = issue_scoped_token(scopes)?;
    database(factory, |db| {
        db.call_method1(
            "execute",
            (
                "INSERT INTO scan_tokens VALUES(?,?,?,?,?,0)",
                (
                    response.as_any().get_item("id")?,
                    digest,
                    name,
                    dump.call1((response.as_any().get_item("scopes")?,))?,
                    clock.call0()?,
                ),
            ),
        )?;
        Ok(())
    })?;
    Ok(response)
}

#[pyfunction]
pub fn scoped_token_list<'py>(
    factory: &Bound<'py, PyAny>,
    operator: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let py = factory.py();
    let sql = if operator {
        "SELECT id,name,scopes,created,revoked FROM scan_tokens ORDER BY created DESC"
    } else {
        "SELECT id,name,scopes,created,revoked FROM scan_tokens"
    };
    let items = PyList::empty(py);
    let dict = py.get_type::<PyDict>();
    let records = database(factory, |db| {
        let cursor = db.call_method1("execute", (sql,))?;
        if operator {
            return Ok(Some(cursor.call_method0("fetchall")?));
        }
        for row in cursor.try_iter()? {
            items.append(dict.call1((row?,))?)?
        }
        Ok(None)
    })?;
    if let Some(records) = records {
        let json = py.import("json")?;
        for row in records.try_iter()? {
            let row = row?;
            let out = dict.call1((&row,))?;
            out.set_item(
                "scopes",
                json.call_method1("loads", (row.get_item("scopes")?,))?,
            )?;
            items.append(out)?;
        }
    }
    let out = PyDict::new(py);
    out.set_item("items", items)?;
    Ok(out)
}

#[pyfunction]
pub fn scoped_token_revoke<'py>(
    factory: &Bound<'py, PyAny>,
    id: &str,
    operator: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let py = factory.py();
    database(factory, |db| {
        let result = db.call_method1(
            "execute",
            ("UPDATE scan_tokens SET revoked=1 WHERE id=?", (id,)),
        )?;
        if operator && !result.getattr("rowcount")?.is_truthy()? {
            return Err(PyErr::from_value(
                py.import("fastapi")?
                    .getattr("HTTPException")?
                    .call1((404, "凭证不存在"))?,
            ));
        }
        Ok(())
    })?;
    let out = PyDict::new(py);
    out.set_item("ok", true)?;
    Ok(out)
}

#[pyfunction]
pub fn scoped_inventory<'py>(
    app: &Bound<'py, PyAny>,
    fetch: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let errors = PyList::empty(py);
    let schemas = PyDict::new(py);
    schemas.set_item("https", app.call_method0("openapi")?)?;
    match fetch.call0() {
        Ok(schema) => schemas.set_item("market", schema)?,
        Err(e)
            if e.is_instance_of::<pyo3::exceptions::PyOSError>(py)
                || e.is_instance_of::<PyValueError>(py) =>
        {
            errors.append(format!("行情接口目录加载失败：{}", e.get_type(py).name()?))?;
        }
        Err(e) => return Err(e),
    }
    let sockets = PyList::empty(py);
    for (path, source, auth) in [
        ("/api/stream", "market", "可信内网行情推送"),
        ("/api/market/stream", "https", "HTTPS 登录会话"),
    ] {
        let row = PyDict::new(py);
        row.set_item("path", path)?;
        row.set_item("source", source)?;
        row.set_item("auth", auth)?;
        sockets.append(row)?;
    }
    let out = PyDict::new(py);
    out.set_item("items", api_inventory(&schemas)?)?;
    out.set_item("schemas", schemas)?;
    out.set_item("errors", errors)?;
    out.set_item("websockets", sockets)?;
    Ok(out)
}

#[pyfunction]
pub fn scoped_require(
    scopes: &Bound<'_, PyAny>,
    method: &str,
    path: &str,
    review: bool,
) -> PyResult<()> {
    let required = scopes::required(method, path, review);
    if !scopes.contains(required)? {
        return Err(PyErr::from_value(
            scopes
                .py()
                .import("fastapi")?
                .getattr("HTTPException")?
                .call1((403, format!("Token 缺少 {required} 权限")))?,
        ));
    }
    Ok(())
}
