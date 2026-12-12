//! Route a cache window through the bulk reader or the current SQLite parameter adapters.
use pyo3::{
    exceptions::{PyOSError, PyOverflowError, PyTypeError},
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString, PyTuple},
};

#[pyfunction]
pub fn adapted_history_rows<'py>(
    py: Python<'py>,
    factory: &Bound<'py, PyAny>,
    scope: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    since: &Bound<'py, PyAny>,
    limit: &Bound<'py, PyAny>,
    before: &Bound<'py, PyAny>,
    through: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let params = PyList::empty(py);
    params.append(scope)?;
    for part in key.try_iter()? {
        params.append(part?)?
    }
    params.append(since)?;
    let mut sql = String::from(
        "SELECT * FROM bars WHERE scope=? AND symbol=? AND period=? AND mode=? AND time>=?",
    );
    if !before.is_none() {
        sql.push_str(" AND time<?");
        params.append(before)?
    }
    if !through.is_none() {
        sql.push_str(" AND time<=? ORDER BY time");
        params.append(through)?
    } else {
        sql.push_str(" ORDER BY time DESC LIMIT ?");
        params.append(limit)?
    }
    let (rows, names) = crate::python_db::with_connection(factory, |db| {
        let cursor = db.call_method0("cursor")?;
        cursor.setattr("row_factory", py.None())?;
        cursor.call_method1("execute", (sql, params))?;
        let names = cursor
            .getattr("description")?
            .try_iter()?
            .map(|entry| entry?.get_item(0))
            .collect::<PyResult<Vec<_>>>()?;
        Ok((cursor.call_method0("fetchall")?, names))
    })?;
    if through.is_none() {
        rows.call_method0("reverse")?;
    }
    let out = PyList::empty(py);
    for row in rows.try_iter()? {
        let row = row?;
        let record = PyDict::new(py);
        for (name, value) in names.iter().zip(row.try_iter()?) {
            record.set_item(name, value?)?
        }
        out.append(record)?;
    }
    Ok(out)
}

#[pyfunction]
#[pyo3(signature=(app,key,since,limit,before,through,observed,session=None))]
pub fn cached_bars<'py>(
    py: Python<'py>,
    app: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    since: &Bound<'py, PyAny>,
    limit: &Bound<'py, PyAny>,
    before: &Bound<'py, PyAny>,
    through: &Bound<'py, PyAny>,
    observed: bool,
    session: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    let symbol = key.get_item(0)?;
    let period = key.get_item(1)?;
    let scope = app.call_method1("scope_for", (&symbol, &period))?;
    let cache = app.getattr("native_cache")?;
    let direct = cache.getattr("read_local")?;
    let kw = PyDict::new(py);
    kw.set_item("batch", true)?;
    let mut bulk = None;
    // SQLite adapters can change even an ordinary int or str. Numeric subclasses may
    // also implement __index__ and bind a different value through __conform__.
    let ordinary = [since, limit, before, through]
        .iter()
        .all(|value| value.is_none() || value.is_exact_instance_of::<PyInt>())
        && scope.is_exact_instance_of::<PyString>()
        && key
            .downcast::<PyTuple>()
            .is_ok_and(|parts| parts.iter().all(|p| p.is_exact_instance_of::<PyString>()));
    if !direct.is_none() && ordinary && !crate::history_write::builtin_adapters(py)? {
        let options = if let Some(session) = session {
            let options = kw.copy()?;
            options.set_item("session", session)?;
            options
        } else {
            kw.clone()
        };
        match direct.call(
            (
                app.getattr("DB")?,
                &scope,
                key,
                since,
                limit,
                before,
                through,
            ),
            Some(&options),
        ) {
            Ok(batch) => bulk = Some(batch),
            Err(e)
                if e.is_instance_of::<PyOSError>(py)
                    || e.is_instance_of::<PyTypeError>(py)
                    || e.is_instance_of::<PyOverflowError>(py) => {}
            Err(e) => return Err(e),
        }
    }
    let fast = bulk.is_some();
    let rows = match bulk {
        Some(b) => b,
        None => cache.call_method1(
            "adapted_history_rows",
            (
                app.getattr("connect_db")?,
                &scope,
                key,
                since,
                limit,
                before,
                through,
            ),
        )?,
    };
    if !rows.is_truthy()? {
        return Ok(PyList::empty(py).into_any());
    }
    let context = app.call_method("_bar_context", (symbol, period, scope), Some(&kw))?;
    let context = context.downcast::<PyTuple>()?;
    let provider = context.get_item(0)?;
    let adjustment = context.get_item(1)?;
    let label = context.get_item(2)?;
    let fields = app.getattr("session_fields")?;
    let native = !app
        .getattr("scan_calendar")?
        .getattr("native_session_fields")?
        .is_none();
    if fast {
        rows.call_method1(
            "project",
            (observed, provider, adjustment, label, fields, native),
        )
    } else {
        cache.call_method1(
            "decode_history",
            (rows, observed, provider, adjustment, label, fields, native),
        )
    }
}
