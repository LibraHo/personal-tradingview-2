//! Browser and agent response projections on the caller's SQLite adapter.
use crate::{python_db::with_connection, settings::http_error};
use nas_market_storage::jobs;
use pyo3::{
    exceptions::PyKeyError,
    prelude::*,
    types::{PyDict, PyList, PySlice, PyTuple},
};
type Obj<'py> = Bound<'py, PyAny>;
type Dict<'py> = Bound<'py, PyDict>;

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(scan_inbox, module)?)?;
    module.add_function(wrap_pyfunction!(scan_event_page, module)?)?;
    module.add_function(wrap_pyfunction!(scan_job_page, module)?)?;
    module.add_function(wrap_pyfunction!(scan_job_response, module)?)?;
    module.add_function(wrap_pyfunction!(scan_health, module)?)?;
    module.add_function(wrap_pyfunction!(scan_sector_args, module)?)?;
    module.add_function(wrap_pyfunction!(scan_sector_response, module)?)?;
    module.add_function(wrap_pyfunction!(scan_bars_args, module)?)?;
    module.add_function(wrap_pyfunction!(scan_bars_response, module)?)?;
    module.add_function(wrap_pyfunction!(scan_token_args, module)?)?;
    module.add_function(wrap_pyfunction!(scan_monitor_changes, module)?)?;
    module.add_function(wrap_pyfunction!(scan_monitor_action, module)?)?;
    module.add_function(wrap_pyfunction!(scan_monitor_detail, module)?)?;
    module.add_function(wrap_pyfunction!(scan_job_source, module)?)?;
    module.add_function(wrap_pyfunction!(scan_run_options, module)?)?;
    module.add_function(wrap_pyfunction!(scan_run_status, module)?)?;
    Ok(())
}

// Single shared V2 workspace. Only advance to an observed event, never
// to the current MAX on write: arrivals after the click must stay unread.
#[pyfunction]
fn scan_inbox<'py>(factory: &Obj<'py>, read: i64, clear: i64) -> PyResult<Dict<'py>> {
    let py = factory.py();
    with_connection(factory, |db| {
        db.call_method1("execute", ("CREATE TABLE IF NOT EXISTS scanner_inbox_state(
            id INTEGER PRIMARY KEY CHECK(id=1), seen INTEGER NOT NULL, cleared INTEGER NOT NULL)",))?;
        if read != 0 || clear != 0 {
            let cursor = read.max(clear);
            if read < 0 || clear < 0 || !db.call_method1("execute",
                ("SELECT 1 FROM scan_events WHERE cursor=?", (cursor,)))?.call_method0("fetchone")?.is_truthy()? {
                return Err(http_error(py, 422, Some("通知位置已变化，请刷新")));
            }
            db.call_method1("execute", ("INSERT INTO scanner_inbox_state VALUES(1,?,?)
              ON CONFLICT(id) DO UPDATE SET seen=max(seen,excluded.seen),cleared=max(cleared,excluded.cleared)",
              (cursor,clear)))?;
        }
        let row = db.call_method1("execute", ("SELECT coalesce(max(seen),0),coalesce(max(cleared),0) FROM scanner_inbox_state",))?.call_method0("fetchone")?;
        let out = PyDict::new(py);
        out.set_item("read", row.get_item(0)?)?;
        out.set_item("clear", row.get_item(1)?)?;
        Ok(out)
    })
}

#[pyfunction]
#[pyo3(signature=(service,after,limit,filters,chart,before=None))]
fn scan_event_page<'py>(
    service: &Obj<'py>,
    after: &Obj<'py>,
    limit: &Obj<'py>,
    filters: [String; 6],
    chart: &Obj<'py>,
    before: Option<i64>,
) -> PyResult<Dict<'py>> {
    let py = service.py();
    if after.lt(0)? || limit.lt(1)? || limit.gt(500)? {
        return Err(http_error(py, 422, Some("分页无效")));
    }
    let limit = limit.extract::<usize>()?;
    let query = jobs::event_page(filters.each_ref().map(String::as_str),before)
        .map_err(|msg| http_error(py, 422, Some(msg)))?;
    let args = PyList::empty(py);
    args.append(after)?;
    for value in filters.into_iter().filter(|s| !s.is_empty()) {
        args.append(value)?;
    }
    if let Some(n) = before {
        args.append(if n == 0 { i64::MAX } else { n })?;
    }
    args.append(limit + 1)?;
    let rows = with_connection(&service.getattr("db")?, |db| {
        db.call_method1("execute", (query, args.to_tuple()))?
            .call_method0("fetchall")
    })?;
    let items = PyList::empty(py);
    let loads = py.import("json")?.getattr("loads")?;
    let mut cursor = after.clone();
    for row in rows.try_iter()?.take(limit) {
        let row = row?;
        cursor = row.get_item(0)?;
        let item = loads
            .call1((row.get_item(1)?,))?
            .downcast_into::<PyDict>()?;
        item.set_item("cursor", &cursor)?;
        let get = |k: &str| item.call_method1("get", (k,));
        let symbol = get("symbol")?;
        let period = get("period")?;
        if symbol.is_truthy()? && period.is_truthy()? {
            item.set_item(
                "chart_url",
                chart.call1((symbol, period, get("session_mode")?))?,
            )?;
        }
        items.append(item)?;
    }
    let out = PyDict::new(py);
    out.set_item("items", items)?;
    out.set_item("next_cursor", cursor)?;
    out.set_item("has_more", rows.len()? > limit)?;
    Ok(out)
}

#[pyfunction]
fn scan_job_page<'py>(
    service: &Obj<'py>,
    market: &str,
    plan_id: &str,
    status: &str,
    limit: usize,
    cursor: &Obj<'py>,
    mixed: bool,
    monitor_id: &str,
) -> PyResult<Dict<'py>> {
    let py = service.py();
    if !matches!(market, "" | "CN" | "US") {
        return Err(http_error(py, 422, Some("市场须为 CN 或 US")));
    }
    if !(1..=100).contains(&limit) {
        return Err(http_error(py, 422, Some("分页无效")));
    }
    let rows = service.call_method1(
        "job_summaries",
        (
            market,
            plan_id,
            status,
            limit + 1,
            cursor,
            mixed,
            monitor_id,
        ),
    )?;
    let more = rows.len()? > limit;
    let out = PyDict::new(py);
    out.set_item(
        "items",
        rows.get_item(PySlice::new(py, 0, limit as isize, 1))?,
    )?;
    out.set_item("has_more", more)?;
    if more {
        let last = rows.get_item(limit - 1)?;
        let stamp = last.call_method1("get", ("created", last.get_item("updated")?))?;
        out.set_item(
            "next_cursor",
            stamp.str()?.add(":")?.add(last.get_item("id")?)?,
        )?;
    } else {
        out.set_item("next_cursor", py.None())?;
    }
    Ok(out)
}

#[pyfunction]
fn scan_job_response<'py>(
    service: &Obj<'py>,
    key: &Obj<'py>,
    summary: bool,
    receipt: bool,
) -> PyResult<Obj<'py>> {
    let py = service.py();
    let id = if receipt {
        if !(1..=128).contains(&key.len()?) {
            return Err(http_error(py, 422, Some("请求编号长度无效")));
        }
        let row = with_connection(&service.getattr("db")?, |db| {
            db.call_method1("execute", (jobs::RECEIPT_JOB, (key,)))?
                .call_method0("fetchone")
        })?;
        if row.is_none() {
            return Err(PyKeyError::new_err(key.clone().unbind()));
        }
        row.get_item(0)?
    } else {
        key.clone()
    };
    let value = service.call_method1("job_view", (id,))?;
    if summary || receipt {
        let data = value.downcast::<PyDict>()?.copy()?;
        for field in jobs::SUMMARY_OMIT {
            data.call_method1("pop", (field, py.None()))?;
        }
        return Ok(data.into_any());
    }
    if value.call_method1("get", ("monitor_id",))?.is_truthy()? {
        value.set_item("push_audit", service.call_method1("push_audit", (&value,))?)?;
    }
    Ok(value)
}

#[pyfunction]
fn scan_health<'py>(service: &Obj<'py>) -> PyResult<Dict<'py>> {
    let py = service.py();
    let monitors = service.call_method1("list", ("monitors",))?;
    let last = with_connection(&service.getattr("db")?, |db| {
        db.call_method1("execute",
        ("SELECT MAX(json_extract(payload,'$.finished')) FROM scan_jobs WHERE json_extract(payload,'$.status')='completed'",))?
        .call_method0("fetchone")?.get_item(0)
    })?;
    let out = PyDict::new(py);
    out.call_method1(
        "update",
        (service.getattr("main")?.call_method0("status")?,),
    )?;
    let worker = service.getattr("worker")?;
    out.set_item(
        "scheduler_running",
        !worker.is_none() && !worker.call_method0("done")?.is_truthy()?,
    )?;
    if last.is_truthy()? {
        out.set_item("last_successful_scan", last)?;
    } else {
        out.set_item("last_successful_scan", 0)?;
    }
    out.set_item("monitor_count", monitors.len()?)?;
    let errors = PyList::empty(py);
    for m in monitors.try_iter()? {
        let m = m?;
        let error = m.call_method1("get", ("last_error",))?;
        if error.is_truthy()? {
            let info = PyDict::new(py);
            info.set_item("id", m.get_item("id")?)?;
            info.set_item("error", error)?;
            errors.append(info)?;
        }
    }
    out.set_item("errors", errors)?;
    Ok(out)
}

#[pyfunction]
fn scan_sector_args<'py>(
    py: Python<'py>,
    market: &str,
    kind: &str,
    page: &str,
) -> PyResult<Bound<'py, PyTuple>> {
    if kind == "theme" {
        ("heatmap", market, kind, page).into_pyobject(py)
    } else {
        ("catalog", market, kind).into_pyobject(py)
    }
}

#[pyfunction]
fn scan_sector_response<'py>(result: &Obj<'py>, query: &str) -> PyResult<Obj<'py>> {
    if query.is_empty() {
        return Ok(result.clone());
    }
    // Keep the provider's cached page, row objects and pagination metadata intact.
    let query = query.to_lowercase();
    let filtered = PyList::empty(result.py());
    for row in result.get_item("rows")?.try_iter()? {
        let row = row?;
        let name = row.get_item("name")?.extract::<String>()?;
        let symbol = row.get_item("symbol")?.extract::<String>()?;
        if format!("{name} {symbol}").to_lowercase().contains(&query) {
            filtered.append(row)?;
        }
    }
    let page = result.downcast::<PyDict>()?.copy()?;
    page.set_item("rows", filtered)?;
    Ok(page.into_any())
}

#[pyfunction]
fn scan_bars_args<'py>(symbol: &Obj<'py>, period: &Obj<'py>) -> PyResult<Bound<'py, PyTuple>> {
    // Route case-insensitively without rewriting the symbol passed to load().
    let market = crate::session_compat::monitor_symbol_market(&symbol.call_method0("upper")?)?;
    (symbol, period, market).into_pyobject(symbol.py())
}

#[pyfunction]
fn scan_token_args<'py>(body: &Dict<'py>) -> PyResult<Bound<'py, PyTuple>> {
    let py = body.py();
    let name = body
        .call_method1("get", ("name", "API"))?
        .str()?
        .get_item(PySlice::new(py, 0, 100, 1))?;
    // Explicit null and empty scope lists must reach the normal validator.
    let scopes = match body.get_item("scopes")? {
        Some(value) => value,
        None => PyList::new(py, ["read"])?.into_any(),
    };
    (name, scopes).into_pyobject(py)
}

#[pyfunction]
fn scan_bars_response<'py>(rows: &Obj<'py>, route: &Obj<'py>) -> PyResult<Dict<'py>> {
    let py = rows.py();
    let last = if rows.is_truthy()? {
        rows.get_item(-1)?
    } else {
        PyDict::new(py).into_any()
    };
    let mut basis = last.call_method1("get", ("adjustment",))?;
    if !basis.is_truthy()? {
        basis = route.call_method1("get", ("adjustment",))?;
    }
    let mut source = route.call_method1("get", ("history",))?;
    if !source.is_truthy()? {
        source = last.call_method1("get", ("provider",))?;
    }
    let mut providers = std::collections::BTreeSet::new();
    for row in rows.try_iter()? {
        let source = row?.call_method1("get", ("provider",))?;
        if source.is_truthy()? {
            providers.insert(source.extract::<String>()?);
        }
    }
    let out = PyDict::new(py);
    out.set_item("bars", rows)?;
    out.set_item("source", source)?;
    out.set_item("bar_providers", PyList::new(py, providers)?)?;
    out.set_item(
        "adjustment",
        if basis.is_truthy()? {
            Some(basis.call_method0("upper")?)
        } else {
            None
        },
    )?;
    out.set_item("session", "regular")?;
    out.set_item("market_sources", route)?;
    Ok(out)
}

#[pyfunction]
fn scan_monitor_changes<'py>(
    service: &Obj<'py>,
    id: &Obj<'py>,
    body: &Dict<'py>,
    model: &Obj<'py>,
) -> PyResult<Dict<'py>> {
    let py = service.py();
    let fields = model.getattr("model_fields")?;
    let mut unknown = Vec::new();
    for key in body.keys().iter() {
        if !fields.contains(&key)? {
            unknown.push(key.extract::<String>()?);
        }
    }
    if !unknown.is_empty() {
        unknown.sort();
        return Err(http_error(
            py,
            422,
            Some(&format!("未知监控配置字段：{}", unknown.join(","))),
        ));
    }
    let current = service.call_method1("get", ("monitors", id))?;
    let values = PyDict::new(py);
    for field in fields.try_iter()? {
        let key = field?;
        if current.contains(&key)? {
            values.set_item(&key, current.get_item(&key)?)?;
        }
    }
    values.update(body.as_mapping())?;
    let validated = model.call((), Some(&values))?.call_method0("model_dump")?;
    let updates = PyDict::new(py);
    for key in body.keys().iter() {
        updates.set_item(&key, validated.get_item(&key)?)?;
    }
    Ok(updates)
}

/// Convert public action names before dispatch. The scheduler only accepts
/// the boolean flag and applies its normal expiry and force-run rules.
#[pyfunction]
fn scan_monitor_action(py: Python<'_>, action: &str) -> PyResult<bool> {
    match action {
        "start" => Ok(true),
        "pause" => Ok(false),
        _ => Err(http_error(py, 422, Some("操作须为 start 或 pause"))),
    }
}

#[pyfunction]
fn scan_monitor_detail<'py>(rows: &Obj<'py>) -> PyResult<Obj<'py>> {
    if !rows.is_truthy()? {
        return Err(http_error(rows.py(), 404, Some("记录不存在")));
    }
    rows.get_item(0)
}

#[pyfunction]
fn scan_job_source(path: &str) -> &'static str {
    if path.contains("/api/scanner/") {
        "browser"
    } else {
        "api"
    }
}

#[pyfunction]
fn scan_run_options<'py>(
    id: &Obj<'py>,
    options: &Obj<'py>,
    key: &Obj<'py>,
    path: &str,
) -> PyResult<Bound<'py, PyTuple>> {
    let py = id.py();
    let mut request = options.get_item("request_id")?;
    if key.is_truthy()? {
        if request.is_truthy()? && request.ne(key)? {
            return Err(http_error(py, 409, Some("请求头与请求体的幂等编号不一致")));
        }
        request = key.clone();
    }
    let source = scan_job_source(path);
    (
        id,
        request,
        options.get_item("force")?,
        options.get_item("reuse_seconds")?,
        source,
    )
        .into_pyobject(py)
}
#[pyfunction]
fn scan_run_status(job: &Obj<'_>, response: &Obj<'_>, retry: bool) -> PyResult<()> {
    let done =
        job.get_item("complete")?.is_truthy()? || !retry && job.get_item("status")?.eq("paused")?;
    response.setattr("status_code", if done { 200 } else { 202 })?;
    let delay = job.call_method1("get", ("retry_after_seconds",))?;
    if delay.is_truthy()? {
        response
            .getattr("headers")?
            .set_item("Retry-After", delay.str()?)?;
    }
    Ok(())
}
