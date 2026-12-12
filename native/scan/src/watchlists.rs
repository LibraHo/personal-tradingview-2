//! Merge read-only provider groups into legacy or dual-market browser workspaces.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PySet, PySlice, PyString},
};
use std::path::PathBuf;

const MARKETS: [&str; 2] = ["US", "CN"];

fn summary(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let out = PyDict::new(py);
    for market in MARKETS {
        let counts = PyDict::new(py);
        counts.set_item("groups", 0)?;
        counts.set_item("symbols", 0)?;
        out.set_item(market, counts)?;
    }
    out.set_item("unsupported_symbols", 0)?;
    Ok(out)
}
fn increment(dict: &Bound<'_, PyAny>, key: &str, n: usize) -> PyResult<()> {
    dict.set_item(key, dict.get_item(key)?.extract::<usize>()? + n)
}
fn get_dict<'py>(value: Bound<'py, PyAny>) -> Bound<'py, PyDict> {
    value
        .downcast_into::<PyDict>()
        .unwrap_or_else(|e| PyDict::new(e.into_inner().py()))
}
fn prefix<'py>(value: &Bound<'py, PyAny>, len: isize) -> PyResult<Bound<'py, PyAny>> {
    value.get_item(PySlice::new(value.py(), 0, len, 1))
}

#[pyfunction]
pub fn watchlist_validate(groups: &Bound<'_, PyAny>) -> PyResult<()> {
    let Ok(rows) = groups.downcast::<PyList>() else {
        return Err(PyValueError::new_err("自选分组须为列表"));
    };
    for row in rows {
        let valid = row.is_instance_of::<PyDict>()
            && ["name", "kind"].iter().all(|k| {
                row.call_method1("get", (*k,))
                    .is_ok_and(|v| v.is_instance_of::<PyString>())
            })
            && row
                .call_method1("get", ("symbols",))?
                .downcast::<PyList>()
                .is_ok_and(|codes| codes.iter().all(|s| s.is_instance_of::<PyString>()));
        if !valid {
            return Err(PyValueError::new_err("自选分组格式无效"));
        }
    }
    Ok(())
}

#[pyfunction]
pub fn watchlist_merge<'py>(
    py: Python<'py>,
    workspace: Bound<'py, PyAny>,
    remote_groups: &Bound<'py, PyAny>,
    provider: &Bound<'py, PyAny>,
    selected_markets: &Bound<'py, PyAny>,
    pattern: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyDict>, Bound<'py, PyDict>)> {
    let mut workspace = get_dict(workspace);
    let markets = match workspace
        .call_method1("get", ("markets",))?
        .downcast_into::<PyDict>()
    {
        Ok(known) => known,
        Err(_) => {
            let markets = PyDict::new(py);
            markets.set_item("US", &workspace)?;
            markets.set_item("CN", PyDict::new(py))?;
            workspace = PyDict::new(py);
            workspace.set_item("activeMarket", "US")?;
            workspace.set_item("markets", &markets)?;
            markets
        }
    };
    let counts = summary(py)?;
    for market in MARKETS {
        let current = get_dict(markets.call_method1("get", (market,))?);
        let groups = current
            .call_method1("get", ("groups",))?
            .downcast_into::<PyList>()
            .unwrap_or_else(|_| PyList::empty(py));
        if groups.is_empty() {
            let defaults = if market == "US" {
                py.import("os")?
                    .call_method1("getenv", ("DEFAULT_SYMBOLS", "US.SNDK,US.SNXX,US.SNDQ"))?
                    .call_method1("split", (",",))?
            } else {
                PyList::empty(py).into_any()
            };
            let group = PyDict::new(py);
            group.set_item("id", "featured")?;
            group.set_item("name", "精选")?;
            group.set_item("symbols", defaults)?;
            // Replace an empty user group list without mutating that original list.
            let replacement = PyList::empty(py);
            replacement.append(group)?;
            current.set_item("groups", replacement)?;
        } else {
            current.set_item("groups", groups)?;
        }
        markets.set_item(market, current)?;
    }
    let namespace = if provider.eq("opend")? {
        PyString::new(py, "moomoo").into_any()
    } else {
        PyString::new(py, "feed-").add(provider)?
    };
    for row in remote_groups.try_iter()? {
        let row = row?;
        let symbols = row.get_item("symbols")?;
        let mut split = [Vec::new(), Vec::new()];
        let mut valid = 0;
        for value in symbols.try_iter()? {
            let value = value?;
            if !pattern.call_method1("fullmatch", (&value,))?.is_truthy()? {
                continue;
            }
            valid += 1;
            if value.call_method1("startswith", ("US.",))?.is_truthy()? {
                split[0].push(value);
            } else if value
                .call_method1("startswith", (("SH.", "SZ."),))?
                .is_truthy()?
            {
                split[1].push(value);
            }
        }
        increment(&counts, "unsupported_symbols", symbols.len()? - valid)?;
        for (market, codes) in MARKETS.into_iter().zip(split) {
            if !selected_markets.contains(market)? {
                continue;
            }
            let groups = markets
                .as_any()
                .get_item(market)?
                .get_item("groups")?
                .downcast_into::<PyList>()?;
            let name = row.get_item("name")?;
            let label = row
                .get_item("kind")?
                .add(":")?
                .add(&name)?
                .call_method0("encode")?;
            let hash = py
                .import("hashlib")?
                .call_method1("sha256", (label,))?
                .call_method0("hexdigest")?;
            let id = namespace.add("-")?.add(prefix(&hash, 16)?)?;
            let mut existing = None;
            for g in &groups {
                if g.is_instance_of::<PyDict>() && g.call_method1("get", ("id",))?.eq(&id)? {
                    existing = Some(g);
                    break;
                }
            }
            let group = if let Some(found) = existing {
                found
            } else {
                if codes.is_empty() {
                    continue;
                }
                let mut display = prefix(&name, 24)?;
                for item in &groups {
                    if item.is_instance_of::<PyDict>()
                        && item.call_method1("get", ("name",))?.eq(&display)?
                    {
                        display = prefix(&prefix(&name, 15)?.add(" · ")?.add(provider)?, 24)?;
                        break;
                    }
                }
                let g = PyDict::new(py);
                g.set_item("id", id)?;
                g.set_item("name", display)?;
                groups.append(&g)?;
                g.into_any()
            };
            let seen = PySet::empty(py)?;
            let unique = PyList::empty(py);
            for code in codes {
                if !seen.contains(&code)? {
                    seen.add(&code)?;
                    unique.append(code)?;
                }
            }
            group.set_item("symbols", &unique)?;
            let area = counts.as_any().get_item(market)?;
            increment(&area, "groups", 1)?;
            increment(&area, "symbols", unique.len())?;
        }
    }
    Ok((workspace, counts))
}

#[pyfunction]
pub fn watchlist_import(
    py: Python<'_>,
    database: PathBuf,
    imports: Py<PyAny>,
    pattern: Py<PyAny>,
    db_error: &Bound<'_, PyAny>,
) -> PyResult<Py<PyAny>> {
    crate::history::bind_sqlite(py)?;
    py.allow_threads(|| {
        nas_market_settings::import_groups(&database, |raw| {
            Python::with_gil(|py| {
                let json = py.import("json")?;
                let raw = crate::settings::cell(py, raw)?.into_bound(py);
                let mut workspace = if raw.is_none() {
                    PyDict::new(py).into_any()
                } else {
                    json.call_method1("loads", (raw,))?
                };
                let counts = summary(py)?;
                let providers = PyList::empty(py);
                let mut group_count = 0;
                for item in imports.bind(py).try_iter()? {
                    let item = item?;
                    let source = item.get_item(0)?;
                    let markets = item.get_item(1)?;
                    let remote = item.get_item(2)?;
                    let (next, part) = watchlist_merge(
                        py,
                        workspace,
                        &remote,
                        &source,
                        &markets,
                        pattern.bind(py),
                    )?;
                    workspace = next.into_any();
                    for area in markets.try_iter()? {
                        let area = area?;
                        counts.set_item(&area, part.as_any().get_item(&area)?)?;
                    }
                    increment(
                        &counts,
                        "unsupported_symbols",
                        part.as_any().get_item("unsupported_symbols")?.extract()?,
                    )?;
                    providers.append(source)?;
                    group_count += remote.len()?;
                }
                let kw = PyDict::new(py);
                kw.set_item("ensure_ascii", false)?;
                let payload = json.call_method("dumps", (&workspace,), Some(&kw))?;
                if payload.len()? > 100_000 {
                    return Err(crate::settings::http_error(
                        py,
                        413,
                        Some("自选分组超出工作区容量"),
                    ));
                }
                let result = PyDict::new(py);
                result.set_item("value", workspace)?;
                result.set_item("summary", counts)?;
                result.set_item("remote_groups", group_count)?;
                result.set_item("providers", providers)?;
                Ok((result.unbind().into_any(), payload.extract::<String>()?))
            })
        })
    })
    .map_err(|e| crate::history_write::sqlite_error(db_error, e))?
}

/// Read each distinct provider once before opening the workspace transaction.
/// This runs on the worker thread so network waits do not stall chart updates.
#[pyfunction]
#[pyo3(signature=(app,market))]
pub fn watchlist_sync(
    py: Python<'_>,
    app: &Bound<'_, PyAny>,
    market: Option<&str>,
) -> PyResult<Py<PyAny>> {
    use crate::settings::http_error;
    if market.is_some_and(|m| !MARKETS.contains(&m)) {
        return Err(http_error(py, 400, Some("市场须为 US 或 CN")));
    }
    let routes = app.getattr("market_data")?;
    let by_source = PyDict::new(py);
    for code in MARKETS
        .into_iter()
        .filter(|code| market.is_none() || market == Some(*code))
    {
        let feed = routes.call_method1("for_market", (code, "watchlists"))?;
        let source = feed.getattr("provider")?.getattr("source_id")?;
        if let Some(entry) = by_source.get_item(&source)? {
            entry.get_item(1)?.call_method1("append", (code,))?;
        } else {
            by_source.set_item(&source, (feed, PyList::new(py, [code])?))?;
        }
    }
    let imports = PyList::empty(py);
    for (source, entry) in by_source {
        let result = entry
            .get_item(0)?
            .call_method1("feature", ("watchlists",))
            .and_then(|fetch| fetch.call0())
            .and_then(|remote| {
                watchlist_validate(&remote)?;
                Ok(remote)
            });
        let remote = match result {
            Ok(groups) => groups,
            Err(error) if error.is_instance_of::<PyValueError>(py) => {
                return Err(http_error(
                    py,
                    422,
                    Some(&error.value(py).str()?.to_string()),
                ))
            }
            Err(error) if error.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                return Err(http_error(
                    py,
                    502,
                    Some(&format!(
                        "读取 {} 自选分组失败：{}",
                        source.str()?,
                        error.value(py).str()?
                    )),
                ))
            }
            Err(error) => return Err(error),
        };
        imports.append((source, entry.get_item(1)?, remote))?;
    }
    watchlist_import(
        py,
        app.getattr("DB")?.extract()?,
        imports.into_any().unbind(),
        app.getattr("SYMBOL_RE")?.unbind(),
        &app.getattr("native_cache")?.getattr("database_error")?,
    )
}
