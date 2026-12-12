//! Discover ordered scan targets, including user groups and optional board membership snapshots.
use crate::order_preview::get;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList},
};

use nas_market_storage::watchlists::{self, Sources};
use std::path::PathBuf;

type Resolution = (Py<PyAny>, Py<PyAny>, Py<PyAny>);

#[pyfunction]
#[pyo3(signature=(db,market,feed,select,database=None,request=None))]
pub fn scan_watchlists<'py>(
    py: Python<'py>,
    db: &Bound<'py, PyAny>,
    market: &Bound<'py, PyAny>,
    feed: &Bound<'py, PyAny>,
    select: &Bound<'py, PyAny>,
    database: Option<PathBuf>,
    request: Option<Resolution>,
) -> PyResult<Bound<'py, PyAny>> {
    let invalid = || PyValueError::new_err("市场须为 US 或 CN");
    let key = market.extract::<Option<String>>().map_err(|_| invalid())?;
    let scopes = watchlists::markets(key.as_deref()).map_err(|_| invalid())?;
    let mut sources = Sources::new();
    for &scope in scopes {
        let source = |feature: &str| -> PyResult<Option<String>> {
            let reader = select.call1((feed, scope, feature))?;
            Ok(Some(if reader.is_truthy()? {
                reader
                    .getattr("provider")?
                    .getattr("source_id")?
                    .extract()?
            } else {
                "opend".into()
            }))
        };
        sources.insert(scope.into(), [source("catalog")?, source("names")?]);
    }
    let json = py.import("json")?;
    let native = if let Some(path) = database {
        crate::history::bind_sqlite(py)?;
        py.allow_threads(|| watchlists::read_path(&path, key.as_deref(), &sources))
            .ok()
            .flatten()
    } else {
        None
    };
    let watch = match native {
        Some(mut watch) => {
            if let Some((scope, snapshot, symbols)) = request.as_ref() {
                let snapshot = snapshot.bind(py);
                let dump = |value: &Bound<'_, PyAny>| {
                    json.call_method1("dumps", (value,))?.extract::<String>()
                };
                let frozen = if snapshot.is_truthy()? {
                    Some(dump(&snapshot.get_item("selected_groups")?))
                } else {
                    None
                };
                if let (Ok(body), Ok(groups)) = (dump(scope.bind(py)), frozen.transpose()) {
                    if let Some(result) =
                        py.allow_threads(|| watch.resolve(&body, groups.as_deref(), key.as_deref()))
                    {
                        let rows = result.map_err(PyValueError::new_err)?;
                        let result = PyDict::new(py);
                        for row in rows {
                            let target = PyDict::new(py);
                            target.set_item("symbol", &row.symbol)?;
                            target.set_item("name", row.name)?;
                            target.set_item("groups", row.groups)?;
                            result.set_item(row.symbol, target)?;
                        }
                        let state = ScanScope {
                            result: result.unbind(),
                            market: market.clone().unbind(),
                            names: py.None(),
                            symbols: symbols.clone_ref(py),
                            boards: PyList::empty(py).into_any().unbind(),
                        };
                        return Ok(Bound::new(py, state)?.into_any());
                    }
                }
            }
            json.call_method1(
                "loads",
                (watch
                    .json()
                    .ok_or_else(|| PyValueError::new_err("自选列表无效"))?,),
            )?
        }
        None => adapter_watchlists(py, db, market, scopes, &sources)?.into_any(),
    };
    match request {
        None => Ok(watch),
        Some((scope, snapshot, symbols)) => {
            let state = ScanScope::new(py, scope.bind(py), &watch, snapshot.bind(py), symbols)?;
            Ok(Bound::new(py, state)?.into_any())
        }
    }
}

// Custom connections, pending transactions and legacy non-UTF-8 SQLite cells.
fn adapter_watchlists<'py>(
    py: Python<'py>,
    db: &Bound<'py, PyAny>,
    market: &Bound<'py, PyAny>,
    scopes: &[&str],
    sources: &Sources,
) -> PyResult<Bound<'py, PyDict>> {
    let row = db
        .call_method1(
            "execute",
            ("SELECT value FROM settings WHERE key='workspace'",),
        )?
        .call_method0("fetchone")?;
    let tables: Vec<String> = db
        .call_method1(
            "execute",
            ("SELECT name FROM sqlite_master WHERE name IN ('radar_cache','scan_symbol_labels')",),
        )?
        .try_iter()?
        .map(|v| v?.get_item(0)?.extract())
        .collect::<PyResult<_>>()?;
    let names = PyDict::new(py);
    let json = py.import("json")?;
    for &scope in scopes {
        let pattern = if scope == "US" { "US.*" } else { "S[HZ].*" };
        for (feature, source) in ["catalog", "names"].into_iter().zip(&sources[scope]) {
            let source = source.as_deref().unwrap_or("opend");
            if source == "opend" && feature == "names" {
                names.call_method1(
                    "update",
                    (db.call_method1(
                        "execute",
                        (
                            "SELECT symbol,name FROM symbol_names WHERE symbol GLOB ?",
                            (pattern,),
                        ),
                    )?,),
                )?;
            } else if source == "opend" && tables.iter().any(|t| t == "radar_cache") {
                for cache in db
                    .call_method1(
                        "execute",
                        (
                            "SELECT payload FROM radar_cache WHERE key LIKE ?",
                            (format!("catalog:{scope}:%"),),
                        ),
                    )?
                    .try_iter()?
                {
                    let content = json.call_method1("loads", (cache?.get_item(0)?,))?;
                    for item in content
                        .call_method1("get", ("rows", PyList::empty(py)))?
                        .try_iter()?
                    {
                        let item = item?;
                        let name = get(&item, "name")?;
                        if name.is_truthy()? {
                            names.set_item(item.get_item("symbol")?, name)?;
                        }
                    }
                }
            } else if tables.iter().any(|t| t == "scan_symbol_labels") {
                names.call_method1("update",(db.call_method1("execute",("SELECT symbol,name FROM scan_symbol_labels WHERE source=? AND capability=? AND symbol GLOB ?",(source,feature,pattern)))?,))?;
            }
        }
    }
    let workspace = if row.is_truthy()? {
        json.call_method1("loads", (row.get_item(0)?,))?
    } else {
        PyDict::new(py).into_any()
    };
    let old = PyDict::new(py);
    old.set_item("US", &workspace)?;
    let markets = workspace.call_method1("get", ("markets", old))?;
    let groups = PyList::empty(py);
    for entry in markets.call_method0("items")?.try_iter()? {
        let entry = entry?;
        let key = entry.get_item(0)?;
        if market.is_truthy()? && !market.eq(&key)? {
            continue;
        }
        for g in entry
            .get_item(1)?
            .call_method1("get", ("groups", PyList::empty(py)))?
            .try_iter()?
        {
            let g = g?;
            let group = PyDict::new(py);
            group.call_method1("update", (&g,))?;
            group.set_item("id", key.add(":")?.add(g.get_item("id")?)?)?;
            group.set_item("market", &key)?;
            groups.append(group)?;
        }
    }
    let out = PyDict::new(py);
    out.set_item("groups", groups)?;
    out.set_item("names", names)?;
    Ok(out)
}

#[pyclass]
pub struct ScanScope {
    result: Py<PyDict>,
    market: Py<PyAny>,
    names: Py<PyAny>,
    symbols: Py<PyAny>,
    #[pyo3(get)]
    boards: Py<PyAny>,
}
impl ScanScope {
    fn in_market(&self, code: &Bound<'_, PyAny>) -> PyResult<bool> {
        let market = self.market.bind(code.py());
        if !market.is_truthy()? {
            return Ok(true);
        }
        if market.eq("US")? {
            code.call_method1("startswith", ("US.",))?.is_truthy()
        } else {
            code.call_method1("startswith", (("SH.", "SZ."),))?
                .is_truthy()
        }
    }
    fn add(
        &self,
        code: &Bound<'_, PyAny>,
        group: Option<&Bound<'_, PyAny>>,
        name: Option<Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let py = code.py();
        if !self
            .symbols
            .bind(py)
            .call_method1("fullmatch", (code,))?
            .is_truthy()?
        {
            return Err(PyValueError::new_err(format!("标的代码无效：{code}")));
        }
        if !self.in_market(code)? {
            return Ok(());
        }
        let result = self.result.bind(py);
        let row = if let Some(r) = result.get_item(code)? {
            r
        } else {
            let row = PyDict::new(py);
            row.set_item("symbol", code)?;
            let name = match name {
                Some(n) if n.is_truthy()? => n,
                _ => self.names.bind(py).call_method1("get", (code, code))?,
            };
            row.set_item("name", name)?;
            row.set_item("groups", PyList::empty(py))?;
            result.set_item(code, &row)?;
            row.into_any()
        };
        if let Some(g) = group {
            let list = row.get_item("groups")?;
            if g.is_truthy()? && !list.contains(g)? {
                list.call_method1("append", (g,))?;
            }
        }
        Ok(())
    }
    fn add_members(&self, rows: &Bound<'_, PyAny>, board: &Bound<'_, PyAny>) -> PyResult<()> {
        for row in rows.try_iter()? {
            let row = row?;
            self.add(
                &row.get_item("symbol")?,
                Some(board),
                Some(row.get_item("name")?),
            )?;
        }
        Ok(())
    }
}
#[pymethods]
impl ScanScope {
    #[new]
    fn new<'py>(
        py: Python<'py>,
        scope: &Bound<'py, PyAny>,
        watch: &Bound<'py, PyAny>,
        snapshot: &Bound<'py, PyAny>,
        symbols: Py<PyAny>,
    ) -> PyResult<Self> {
        let groups = if snapshot.is_truthy()? {
            snapshot.get_item("selected_groups")?
        } else {
            watch.get_item("groups")?
        };
        let mut state = Self {
            market: get(scope, "market")?.unbind(),
            names: watch.get_item("names")?.unbind(),
            result: PyDict::new(py).unbind(),
            boards: PyList::empty(py).into_any().unbind(),
            symbols,
        };
        let kind = scope.call_method1("get", ("kind", "all"))?;
        if kind.eq("all")? || kind.eq("groups")? || kind.eq("favorites")? {
            for g in groups.try_iter()? {
                let g = g?;
                if kind.eq("groups")?
                    && !scope
                        .call_method1("get", ("groups", PyList::empty(py)))?
                        .contains(g.get_item("id")?)?
                {
                    continue;
                }
                if kind.eq("favorites")?
                    && !g
                        .get_item("id")?
                        .call_method1("endswith", (":radar-favorites",))?
                        .is_truthy()?
                {
                    continue;
                }
                for code in g
                    .call_method1("get", ("symbols", PyList::empty(py)))?
                    .try_iter()?
                {
                    state.add(&code?, Some(&g.get_item("name")?), None)?;
                }
            }
        } else if kind.eq("symbols")? {
            for code in scope
                .call_method1("get", ("symbols", PyList::empty(py)))?
                .try_iter()?
            {
                let code = code?;
                if !state.in_market(&code)? {
                    return Err(PyValueError::new_err(format!(
                        "所选代码不属于当前市场：{code}"
                    )));
                }
                state.add(&code, None, None)?;
                for g in groups.try_iter()? {
                    let g = g?;
                    if g.call_method1("get", ("symbols", PyList::empty(py)))?
                        .contains(&code)?
                    {
                        state.add(&code, Some(&g.get_item("name")?), None)?;
                    }
                }
            }
        } else if kind.eq("members")? {
            state.boards = scope
                .call_method1("get", ("symbols", PyList::empty(py)))?
                .unbind();
        } else {
            return Err(PyValueError::new_err("扫描范围无效"));
        }
        Ok(state)
    }
    fn restore(&self, board: &Bound<'_, PyAny>, frozen: &Bound<'_, PyAny>) -> PyResult<bool> {
        if !self.in_market(board)? {
            return Err(PyValueError::new_err(format!(
                "所选板块不属于当前市场：{board}"
            )));
        }
        if !frozen.is_none() && frozen.contains(board)? {
            self.add_members(&frozen.get_item(board)?, board)?;
            return Ok(true);
        }
        Ok(false)
    }
    fn received(
        &self,
        board: &Bound<'_, PyAny>,
        members: &Bound<'_, PyAny>,
        frozen: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        if get(members, "stale")?.is_truthy()? {
            return Err(PyValueError::new_err("板块成分目录过期"));
        }
        let rows = members.get_item("rows")?;
        if !frozen.is_none() {
            let reduced = PyList::empty(board.py());
            for row in rows.try_iter()? {
                let row = row?;
                let r = PyDict::new(board.py());
                for k in ["symbol", "name"] {
                    r.set_item(k, row.get_item(k)?)?;
                }
                reduced.append(r)?;
            }
            frozen.set_item(board, reduced)?;
        }
        self.add_members(&rows, board)
    }
    fn check(&self, py: Python<'_>, allow_empty: bool) -> PyResult<()> {
        let n = self.result.bind(py).len();
        if n == 0 && !allow_empty {
            return Err(PyValueError::new_err("扫描范围为空"));
        }
        if n > 10000 {
            return Err(PyValueError::new_err("扫描范围超过 10000"));
        }
        Ok(())
    }
    fn missing<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        for (market, us) in [("CN", false), ("US", true)] {
            let batches = PyList::empty(py);
            let mut batch = PyList::empty(py);
            for (code, row) in self.result.bind(py).iter() {
                if !row.get_item("name")?.eq(&code)?
                    || code.call_method1("startswith", ("US.",))?.is_truthy()? != us
                {
                    continue;
                }
                batch.append(code)?;
                if batch.len() == 100 {
                    batches.append(batch)?;
                    batch = PyList::empty(py);
                }
            }
            if !batch.is_empty() {
                batches.append(batch)?;
            }
            if !batches.is_empty() {
                out.append((market, batches))?;
            }
        }
        Ok(out)
    }
    fn labels<'py>(
        &self,
        batch: &Bound<'py, PyAny>,
        received: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let names = PyDict::new(batch.py());
        for code in batch.try_iter()? {
            let code = code?;
            if received.call_method1("get", (&code,))?.is_truthy()? {
                let name = received.get_item(&code)?;
                names.set_item(&code, &name)?;
                self.result
                    .bind(batch.py())
                    .as_any()
                    .get_item(code)?
                    .set_item("name", name)?;
            }
        }
        Ok(names)
    }
    fn rows<'py>(&self, py: Python<'py>) -> Bound<'py, PyList> {
        self.result.bind(py).values()
    }
}

use crate::scan_io::{Io, ScanRequest};
use crate::scan_load::optional;

#[pyfunction]
pub fn scan_resolve(
    targets: Py<ScanScope>,
    service: Py<PyAny>,
    app: Py<PyAny>,
    cached_names_only: bool,
    available: Py<PyAny>,
    frozen: Py<PyAny>,
) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let (thread, boards, gated) = Python::with_gil(|py| -> PyResult<_> {
            let boards = targets
                .borrow(py)
                .boards
                .bind(py)
                .try_iter()?
                .map(|v| v.map(Bound::unbind))
                .collect::<PyResult<Vec<_>>>()?;
            Ok((
                app.bind(py)
                    .getattr("asyncio")?
                    .getattr("to_thread")?
                    .unbind(),
                boards,
                available.bind(py).is_truthy()?,
            ))
        })?;
        for board in boards {
            if Python::with_gil(|py| targets.borrow(py).restore(board.bind(py), frozen.bind(py)))? {
                continue;
            }
            if gated {
                let check = Python::with_gil(|py| {
                    let market = app.bind(py).call_method1("market_of", (board.bind(py),))?;
                    available.bind(py).call1((market,)).map(Bound::unbind)
                })?;
                let session = io.wait(check).await?;
                if !Python::with_gil(|py| session.bind(py).is_truthy())? {
                    continue;
                }
            }
            let lookup = Python::with_gil(|py| {
                thread
                    .bind(py)
                    .call1((
                        service.bind(py).getattr("radar")?.getattr("members")?,
                        board.bind(py),
                    ))
                    .map(Bound::unbind)
            })?;
            let members = io.wait(lookup).await?;
            Python::with_gil(|py| {
                targets
                    .borrow(py)
                    .received(board.bind(py), members.bind(py), frozen.bind(py))
            })?;
        }
        Python::with_gil(|py| targets.borrow(py).check(py, gated))?;
        if !cached_names_only {
            resolve_names(&io, &targets, &service, &app, &thread).await?;
        }
        Ok(Python::with_gil(|py| {
            targets.borrow(py).rows(py).into_any().unbind()
        }))
    })
}

async fn resolve_names(
    io: &Io,
    targets: &Py<ScanScope>,
    service: &Py<PyAny>,
    app: &Py<PyAny>,
    thread: &Py<PyAny>,
) -> PyResult<()> {
    type Batches = Vec<(String, Vec<Py<PyAny>>)>;
    let (feed, missing) = Python::with_gil(|py| -> PyResult<_> {
        let feed = optional(&service.bind(py).getattr("main")?, "market_data")?;
        Ok((
            feed.unbind(),
            targets.borrow(py).missing(py)?.extract::<Batches>()?,
        ))
    })?;
    for (market, batches) in missing {
        let route = Python::with_gil(|py| -> PyResult<_> {
            let reader = app
                .bind(py)
                .call_method1("select_feed", (feed.bind(py), market, "names"))?;
            let routed = reader.is_truthy()?;
            let provider = if routed {
                reader.getattr("provider")?
            } else {
                optional(&service.bind(py).getattr("main")?, "bridge")?
            };
            let names = optional(&provider, "names")?;
            Ok(names
                .is_truthy()?
                .then(|| (names.unbind(), provider.unbind(), routed)))
        })?;
        let Some((names, provider, routed)) = route else {
            continue;
        };
        for batch in batches {
            let request = Python::with_gil(|py| {
                thread
                    .bind(py)
                    .call1((names.bind(py), batch.bind(py)))
                    .map(Bound::unbind)
            })?;
            let received = io.wait(request).await?;
            let write = Python::with_gil(|py| -> PyResult<_> {
                let labels = targets
                    .borrow(py)
                    .labels(batch.bind(py), received.bind(py))?;
                if !routed {
                    return Ok(None);
                }
                let source = provider.bind(py).getattr("source_id")?;
                if source.eq("opend")? {
                    return Ok(None);
                }
                Ok(Some(
                    thread
                        .bind(py)
                        .call1((
                            app.bind(py).getattr("save_labels")?,
                            service.bind(py).getattr("db")?,
                            source,
                            "names",
                            labels,
                        ))?
                        .unbind(),
                ))
            })?;
            if let Some(write) = write {
                io.wait(write).await?;
            }
        }
    }
    Ok(())
}
