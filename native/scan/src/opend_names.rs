//! Read security names and refresh expired entries in exchange order.
use crate::python_db::{with_connection, with_manager};
use pyo3::{
    exceptions::PyException,
    prelude::*,
    types::{PyDict, PyList},
};

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn opend_cached_names<'py>(
    bridge: &Obj<'py>,
    symbols: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<(Bound<'py, PyDict>, Bound<'py, PyList>)> {
    let py = bridge.py();
    let placeholders = symbols
        .try_iter()?
        .map(|s| s.map(|_| "?"))
        .collect::<PyResult<Vec<_>>>()?
        .join(",");
    let sql = format!("SELECT * FROM symbol_names WHERE symbol IN ({placeholders})");
    let cached = with_connection(&bridge.getattr("connect_db")?, |db| {
        let records = PyDict::new(py);
        for row in db.call_method1("execute", (sql, symbols))?.try_iter()? {
            let row = row?;
            records.set_item(row.get_item("symbol")?, row)?;
        }
        Ok(records)
    })?;
    let cutoff = clock.call_method0("time")?.sub(86400)?;
    let missing = PyList::empty(py);
    for code in symbols.try_iter()? {
        let code = code?;
        if match cached.get_item(&code)? {
            Some(row) => row.get_item("updated")?.lt(&cutoff)?,
            None => true,
        } {
            missing.append(code)?;
        }
    }
    let names = PyDict::new(py);
    for (code, row) in cached {
        names.set_item(code, row.get_item("name")?)?;
    }
    Ok((names, missing))
}

fn refresh(
    bridge: &Obj<'_>,
    exchange: &str,
    codes: &Bound<'_, PyList>,
    result: &Obj<'_>,
    clock: &Obj<'_>,
    success: &Obj<'_>,
) -> PyResult<()> {
    let py = bridge.py();
    bridge.call_method0("rate_limit")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("market", exchange)?;
    kwargs.set_item("code_list", codes)?;
    let (status, frame) = crate::opend_static::query(&bridge.call_method0("ensure")?, &kwargs)?;
    if status.ne(success)? {
        return Ok(());
    }
    let rows = PyList::empty(py);
    let found = PyDict::new(py);
    if let Ok(page) = frame.downcast::<crate::opend_static::Names>() {
        for (code, name, _) in &page.borrow().rows {
            if !name.is_empty() {
                rows.append((code, name, clock.call_method0("time")?))?;
                found.set_item(code, name)?;
            }
        }
    } else {
        for row in frame.call_method1("to_dict", ("records",))?.try_iter()? {
            let row = row?;
            if row.call_method1("get", ("name",))?.is_truthy()? {
                let code = row.get_item("code")?.str()?;
                let name = row.call_method1("get", ("name",))?;
                let name = if name.is_truthy()? {
                    name.str()?
                } else {
                    pyo3::types::PyString::new(py, "")
                };
                rows.append((&code, &name, clock.call_method0("time")?))?;
                found.set_item(code, name)?;
            }
        }
    }
    with_connection(&bridge.getattr("connect_db")?, |db| {
        db.call_method1(
            "executemany",
            ("INSERT OR REPLACE INTO symbol_names VALUES(?,?,?)", rows),
        )?;
        Ok(())
    })?;
    result.call_method1("update", (found,))?;
    bridge.setattr("last_activity", clock.call_method0("monotonic")?)
}

#[pyfunction]
pub fn opend_names<'py>(
    bridge: &Obj<'py>,
    symbols: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = bridge.py();
    let (result, missing): (Obj, Obj) =
        bridge.call_method1("cached_names", (symbols,))?.extract()?;
    if !missing.is_truthy()? {
        return Ok(result);
    }
    let success = py.import("moomoo")?.getattr("RET_OK")?;
    with_manager(&bridge.getattr("lock")?, |_| {
        // A competing request can fill the cache while this request waits for the SDK.
        let (found, missing): (Obj, Obj) =
            bridge.call_method1("cached_names", (missing,))?.extract()?;
        result.call_method1("update", (found,))?;
        for exchange in ["SH", "SZ", "US"] {
            let codes = PyList::empty(py);
            let prefix = format!("{exchange}.");
            for code in missing.try_iter()? {
                let code = code?;
                if code
                    .call_method1("startswith", (prefix.as_str(),))?
                    .is_truthy()?
                {
                    codes.append(code)?;
                }
            }
            if !codes.is_empty() {
                if let Err(err) = refresh(bridge, exchange, &codes, &result, clock, &success) {
                    if !err.is_instance_of::<PyException>(py) {
                        return Err(err);
                    }
                }
            }
        }
        Ok(result)
    })
}
