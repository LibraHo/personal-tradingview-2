//! OpenD directory membership, refresh receipts and versioned search snapshots.
use crate::{python_db::with_connection, symbol_search::SymbolDirectory};
use nas_market_storage::directory;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyList, PySet, PyTuple},
};
use std::collections::HashSet;

#[pyfunction]
pub fn directory_sources(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let sources = PyDict::new(py);
    for exchange in ["SH", "SZ", "US"] {
        for (vendor, kind, suffix) in [
            ("STOCK", "stock", ""),
            ("ETF", "etf", ".ETF"),
            ("IDX", "index", ".IDX"),
        ] {
            if exchange != "US" || kind != "index" {
                sources.set_item(
                    format!("symbol_directory.{exchange}{suffix}"),
                    (exchange, vendor, kind),
                )?;
            }
        }
    }
    Ok(sources)
}

fn eligible(py: Python<'_>, code: &str, exchange: &str, kind: &str) -> PyResult<bool> {
    let Some((prefix, ticker)) = code.split_once('.') else {
        return Ok(false);
    };
    if prefix != exchange {
        return Ok(false);
    }
    if exchange == "US" {
        return Ok((1..=12).contains(&ticker.len())
            && ticker
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase() || b == b'.'));
    }
    if ticker.chars().count() != 6
        || kind == "stock"
            && !(exchange == "SH" && ticker.starts_with('6')
                || exchange == "SZ" && ticker.starts_with(['0', '3']))
    {
        return Ok(false);
    }
    if ticker.is_ascii() {
        return Ok(ticker.bytes().all(|c| c.is_ascii_digit()));
    }
    // Python's regex \d includes Unicode decimal digits. SQLite's GLOB is ASCII here only for uncategorised names.
    pyo3::types::PyString::new(py, ticker)
        .call_method0("isdecimal")?
        .extract()
}

#[pyfunction]
pub fn directory_replace(
    py: Python<'_>,
    connect: &Bound<'_, PyAny>,
    key: &str,
    exchange: &str,
    kind: &str,
    frame: &Bound<'_, PyAny>,
    now: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let names = PyList::empty(py);
    let kinds = PyList::empty(py);
    if let Ok(page) = frame.downcast::<crate::opend_static::Names>() {
        for (code, name, active) in &page.borrow().rows {
            let name =
                name.trim_matches(|c: char| c.is_whitespace() || (28..=31).contains(&(c as u32)));
            if *active && !name.is_empty() && eligible(py, code, exchange, kind)? {
                names.append((code, name, now))?;
                kinds.append((code, kind))?;
            }
        }
    } else {
        for row in frame.call_method1("to_dict", ("records",))?.try_iter()? {
            let row = row?;
            let code = row.call_method1("get", ("code", ""))?.str()?;
            let name = row.call_method1("get", ("name",))?;
            let name = if name.is_truthy()? {
                name.str()?.call_method0("strip")?.extract::<String>()?
            } else {
                String::new()
            };
            if !name.is_empty()
                && eligible(py, &code.extract::<String>()?, exchange, kind)?
                && !row.call_method1("get", ("delisting", false))?.is_truthy()?
            {
                names.append((&code, name, now))?;
                kinds.append((code, kind))?;
            }
        }
    }
    if names.is_empty() {
        return Err(PyValueError::new_err("证券目录为空"));
    }
    with_connection(connect, |db| {
        db.call_method1(
            "execute",
            (
                "UPDATE symbol_kinds SET kind='inactive' WHERE symbol GLOB ? AND kind=?",
                (format!("{exchange}.*"), kind),
            ),
        )?;
        db.call_method1(
            "executemany",
            ("INSERT OR REPLACE INTO symbol_names VALUES(?,?,?)", names),
        )?;
        db.call_method1(
            "executemany",
            ("INSERT OR REPLACE INTO symbol_kinds VALUES(?,?)", kinds),
        )?;
        db.call_method1(
            "execute",
            (
                "INSERT OR REPLACE INTO settings VALUES(?,?)",
                (key, now.str()?),
            ),
        )?;
        Ok(())
    })
}

#[pyfunction]
pub fn directory_pending(
    db: &Bound<'_, PyAny>,
    directories: &Bound<'_, PyDict>,
    markets: &Bound<'_, PyAny>,
    since: f64,
) -> PyResult<Vec<String>> {
    let sql =
        "SELECT key FROM settings WHERE key GLOB 'symbol_directory.*' AND CAST(value AS REAL)>?";
    let cursor = db.call_method1("execute", (sql, (since,)))?;
    let fresh = cursor
        .try_iter()?
        .map(|row| row?.get_item(0)?.extract())
        .collect::<PyResult<HashSet<String>>>()?;
    let mut result = Vec::new();
    for (key, parts) in directories {
        let key: String = key.extract()?;
        if !fresh.contains(&key)
            && markets.contains(if parts.get_item(0)?.eq("US")? {
                "US"
            } else {
                "CN"
            })?
        {
            result.push(key)
        }
    }
    Ok(result)
}

fn snapshot(db: &Bound<'_, PyAny>, market: &str) -> PyResult<SymbolDirectory> {
    let mut rows = Vec::new();
    let sql = directory::snapshot_sql(market == "US");
    for entry in db.call_method1("execute", (sql,))?.try_iter()? {
        let entry = entry?;
        let code = entry.get_item(0)?;
        let name = entry.get_item(1)?;
        let kind = entry.get_item(2)?;
        rows.push((
            code.extract()?,
            name.extract()?,
            if kind.is_truthy()? {
                kind.extract()?
            } else {
                "stock".into()
            },
            0,
            code.call_method0("lower")?.extract()?,
            name.call_method1("replace", (" ", ""))?
                .call_method0("lower")?
                .extract()?,
        ));
    }
    if market == "CN" {
        for (code, name) in directory::ETFS {
            let kind = db
                .call_method1(
                    "execute",
                    ("SELECT kind FROM symbol_kinds WHERE symbol=?", (code,)),
                )?
                .call_method0("fetchone")?;
            if kind.is_none() || kind.get_item(0)?.eq("etf")? {
                rows.push((
                    code.into(),
                    name.into(),
                    "etf".into(),
                    1,
                    code.to_lowercase(),
                    name.to_lowercase(),
                ));
            }
        }
    }
    Ok(SymbolDirectory::new(rows))
}

#[pyfunction]
pub fn directory_search<'py>(
    py: Python<'py>,
    bridge: &Bound<'py, PyAny>,
    connect: &Bound<'py, PyAny>,
    query: &Bound<'py, PyAny>,
    limit: usize,
    market: &str,
    directories: &Bound<'py, PyDict>,
    time: &Bound<'py, PyAny>,
    max_age: f64,
) -> PyResult<Bound<'py, PyDict>> {
    let query = pyo3::types::PyString::new(py, "")
        .call_method1("join", (query.call_method0("split")?,))?
        .call_method0("lower")?;
    let (active, pending) = with_connection(connect, |db| {
        let version = PyList::empty(py);
        let fresh = PySet::empty(py)?;
        let us = market == "US";
        let sql = "SELECT key,value FROM settings WHERE key GLOB 'symbol_directory.*' ORDER BY key";
        let cursor = db.call_method1("execute", (sql,))?;
        for pair in cursor.try_iter()? {
            let pair = pair?;
            let key = pair.get_item(0)?;
            if key.contains(".US")? != us {
                continue;
            }
            let value = pair.get_item(1)?;
            version.append((&key, &value))?;
            let updated = py.get_type::<PyFloat>().call1((value,))?.extract::<f64>()?;
            if updated > time.call_method0("time")?.extract::<f64>()? - max_age {
                fresh.add(key)?;
            }
        }
        let pending = PySet::empty(py)?;
        for (key, parts) in directories {
            if parts.get_item(0)?.eq("US")? == us && !fresh.contains(&key)? {
                pending.add(key)?;
            }
        }
        let version = PyTuple::new(py, version.iter())?;
        let cache = bridge
            .getattr("__dict__")?
            .call_method1("setdefault", ("_search_rows", PyDict::new(py)))?;
        let cached = cache.call_method1("get", (market,))?;
        let active = if !cached.is_none()
            && cached.get_item(0)?.eq(&version)?
            && cached.get_item(1)?.gt(time.call_method0("monotonic")?)?
        {
            cached.get_item(2)?
        } else {
            let expires = time.call_method0("monotonic")?.extract::<f64>()? + 30.;
            let active = Bound::new(py, snapshot(db, market)?)?.into_any();
            cache.set_item(market, (version, expires, &active))?;
            active
        };
        Ok((active, pending))
    })?;
    let out = PyDict::new(py);
    out.set_item("results", active.call_method1("search", (query, limit))?)?;
    let stale = !pending.is_empty();
    let refreshing = !pending
        .call_method1("isdisjoint", (bridge.getattr("refreshing_directories")?,))?
        .is_truthy()?;
    out.set_item("stale", stale)?;
    out.set_item("refreshing", refreshing)?;
    out.set_item("source", "nas_cache")?;
    out.set_item("message", directory::message(stale, refreshing))?;
    Ok(out)
}

/// One refresh cycle in the directory's dedicated worker thread.
#[pyfunction]
pub fn directory_cycle<'py>(
    py: Python<'py>,
    module: &Bound<'py, PyAny>,
    bridge: &Bound<'py, PyAny>,
    connect: &Bound<'py, PyAny>,
    stop: &Bound<'py, PyAny>,
    factory: &Bound<'py, PyAny>,
    markets: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let dirs = module.getattr("DIRECTORIES")?;
    let keys = with_connection(connect, |db| {
        let since = module
            .getattr("time")?
            .call_method0("time")?
            .extract::<f64>()?
            - module.getattr("MAX_AGE")?.extract::<f64>()?;
        directory_pending(db, dirs.downcast()?, markets, since)
    })?;
    let socket = std::env::var_os("NAS_MARKET_UPSTREAM_SOCKET").map(std::path::PathBuf::from);
    let notify = |pending: &[String]| {
        if let Some(socket) = socket.as_deref() {
            // Missing status tells the listener to ask the live worker.
            if directory::publish(socket, pending).is_err() {
                let _ = std::fs::remove_file(socket.with_extension("directory"));
            }
        }
    };
    if keys.is_empty() {
        notify(&[]);
        return Ok(());
    }
    let dedicated = factory.is_truthy()?;
    let session = if dedicated {
        factory.call0()?
    } else {
        bridge.clone()
    };
    let frozen = py.get_type::<pyo3::types::PyFrozenSet>();
    bridge.setattr(
        "refreshing_directories",
        frozen.call1((PyList::new(py, &keys)?,))?,
    )?;
    notify(&keys);
    let result = (|| -> PyResult<()> {
        for (index, key) in keys.iter().enumerate() {
            if stop.call_method0("is_set")?.is_truthy()? {
                break;
            }
            if let Err(error) = module.call_method1("refresh_directory", (&session, connect, key)) {
                if !error.is_instance_of::<pyo3::exceptions::PyException>(py) {
                    return Err(error);
                }
                module.getattr("LOG")?.call_method1(
                    "warning",
                    ("Could not update %s: %s", &key, error.value(py)),
                )?;
            }
            let one = PySet::new(py, [key])?;
            bridge.setattr(
                "refreshing_directories",
                bridge.getattr("refreshing_directories")?.sub(one)?,
            )?;
            notify(&keys[index + 1..]);
        }
        Ok(())
    })();
    notify(&[]);
    bridge.setattr("refreshing_directories", frozen.call0()?)?;
    if dedicated {
        let ctx = session.getattr("ctx")?;
        if ctx.is_truthy()? {
            ctx.call_method0("close")?;
        }
    }
    result
}

#[pyfunction]
pub fn directory_refresh(
    host: &Bound<'_, PyAny>,
    bridge: &Bound<'_, PyAny>,
    connect: &Bound<'_, PyAny>,
    key: &str,
) -> PyResult<()> {
    let py = host.py();
    let ok = py.import("moomoo")?.getattr("RET_OK")?;
    let (exchange, stock_type, kind): (String, String, String) =
        host.getattr("DIRECTORIES")?.get_item(key)?.extract()?;
    let time = host.getattr("time")?;
    let frame = crate::python_db::with_manager(&bridge.getattr("lock")?, |_| {
        bridge.call_method0("rate_limit")?;
        let opts = PyDict::new(py);
        opts.set_item("market", &exchange)?;
        opts.set_item("stock_type", stock_type)?;
        let (status, frame) = crate::opend_static::query(&bridge.call_method0("ensure")?, &opts)?;
        bridge.setattr("last_activity", time.call_method0("monotonic")?)?;
        if status.ne(ok)? {
            return Err(pyo3::exceptions::PyRuntimeError::new_err(
                "证券目录请求失败",
            ));
        }
        Ok(frame)
    })?;
    directory_replace(
        py,
        connect,
        key,
        &exchange,
        &kind,
        &frame,
        &time.call_method0("time")?,
    )
}
