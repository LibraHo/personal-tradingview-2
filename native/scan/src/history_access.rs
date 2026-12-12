//! All projection paths (live rows, SQLite batches and the optional loopback
//! reader) use the series' actual provider to determine timestamp semantics.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList, PyTuple},
};
type Obj<'py> = Bound<'py, PyAny>;

#[pyclass(frozen)]
struct Labels {
    market: Py<PyAny>,
    history: Py<PyAny>,
    symbol: Py<PyAny>,
    period: Py<PyAny>,
}
#[pymethods]
impl Labels {
    fn __call__<'py>(&self, py: Python<'py>, provider: &Obj<'py>) -> PyResult<Obj<'py>> {
        let history = self.history.bind(py);
        let feed = if history
            .getattr("provider")?
            .getattr("source_id")?
            .eq(provider)?
        {
            history.clone()
        } else {
            self.market
                .bind(py)
                .call_method1("for_market", (&self.symbol, "live"))?
        };
        feed.call_method1("time_label", (&self.symbol, &self.period))
    }
}

pub(super) fn project<'py>(
    app: &Obj<'py>,
    symbol: &Obj<'py>,
    period: &Obj<'py>,
    scope: &Obj<'py>,
    rows: &Obj<'py>,
    observed: bool,
    bulk: bool,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    let raw = scope.extract::<String>()?;
    let mut parts = raw.split('/');
    let (Some(sources), Some(adjustment), Some(_), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(PyValueError::new_err("invalid history cache scope"));
    };
    let provider = sources.split('~').next().unwrap_or_default();
    let market = app.getattr("market_data")?;
    let labels = Bound::new(
        py,
        Labels {
            history: market.call_method1("for_market", (symbol,))?.unbind(),
            market: market.unbind(),
            symbol: symbol.clone().unbind(),
            period: period.clone().unbind(),
        },
    )?;
    let fields = app.getattr("session_fields")?;
    let native = !app
        .getattr("scan_calendar")?
        .getattr("native_session_fields")?
        .is_none();
    if bulk {
        rows.call_method1(
            "project",
            (observed, provider, adjustment, labels, fields, native),
        )
    } else {
        app.getattr("native_cache")?.call_method1(
            "decode_history",
            (rows, observed, provider, adjustment, labels, fields, native),
        )
    }
}

#[pyfunction]
pub fn history_row<'py>(app: &Obj<'py>, row: &Obj<'py>, observed: bool) -> PyResult<Obj<'py>> {
    let py = app.py();
    let data = py.get_type::<PyDict>().call1((row,))?;
    let symbol = data.get_item("symbol")?;
    let period = data.get_item("period")?;
    let mut scope = data.call_method1("get", ("scope",))?;
    if !scope.is_truthy()? {
        scope = app.call_method1("scope_for", (&symbol, &period))?;
    }
    let rows = PyList::new(py, [data])?;
    project(
        app,
        &symbol,
        &period,
        &scope,
        rows.as_any(),
        observed,
        false,
    )?
    .get_item(0)
}

#[pyfunction]
pub fn recent_history<'py>(
    app: &Obj<'py>,
    key: &Obj<'py>,
    days: &Obj<'py>,
    limit: &Obj<'py>,
    observed: bool,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    // V1 uses New York wall days even for CN history. Keep the caller's clock
    // and timezone object so DST transitions never become a fixed 86400s step.
    let now = app
        .getattr("datetime")?
        .call_method1("now", (app.getattr("ET")?,))?;
    let since = wall_day(app, &now, days)?
        .call_method0("timestamp")?
        .call_method0("__int__")?;
    let cache = app.getattr("native_cache")?;
    if cache.getattr("PORT")?.is_truthy()? && limit.ge(0)? && limit.le(10000)? {
        let symbol = key.get_item(0)?;
        let period = key.get_item(1)?;
        let scope = app.call_method1("scope_for", (&symbol, &period))?;
        let rows = cache.call_method1("read", (app.getattr("DB")?, &scope, key, &since, limit))?;
        if !rows.is_none() {
            return project(app, &symbol, &period, &scope, &rows, observed, false);
        }
    }
    let args = PyDict::new(py);
    args.set_item("include_observation", observed)?;
    app.call_method("_read_cached_bars", (key, since, limit), Some(&args))
}

#[pyfunction]
pub fn history_loopback<'py>(
    py: Python<'py>,
    port: &Obj<'py>,
    database: &Obj<'py>,
    scope: &Obj<'py>,
    key: &Obj<'py>,
    since: &Obj<'py>,
    limit: &Obj<'py>,
) -> PyResult<Option<Obj<'py>>> {
    let parsed = py
        .get_type::<pyo3::types::PyInt>()
        .call1((port,))
        .and_then(|n| n.extract::<u16>());
    let Ok(port @ 1..) = parsed else {
        return Ok(None);
    };
    let path = py
        .import("pathlib")?
        .getattr("Path")?
        .call1((database,))?
        .call_method0("resolve")?
        .str()?
        .to_string();
    let params = [
        ("database", path),
        ("scope", scope.str()?.to_string()),
        ("symbol", key.get_item(0)?.str()?.to_string()),
        ("period", key.get_item(1)?.str()?.to_string()),
        ("mode", key.get_item(2)?.str()?.to_string()),
        ("since", since.str()?.to_string()),
        ("limit", limit.str()?.to_string()),
    ];
    let bytes = py.allow_threads(move || {
        let url = format!("http://127.0.0.1:{port}/internal/cache/bars");
        let mut response = crate::agent_client::direct_client(6, "nas-market-cache")
            .get(url.as_str())
            .query_pairs(params)
            .header("Connection", "close")
            .call()
            .ok()?;
        if response.status().as_u16() != 200 {
            return None;
        }
        response
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .ok()
    });
    let Some(bytes) = bytes else { return Ok(None) };
    let rows = match py
        .import("json")?
        .call_method1("loads", (PyBytes::new(py, &bytes),))
    {
        Ok(rows) => rows,
        Err(e) if e.is_instance_of::<PyValueError>(py) => return Ok(None),
        Err(e) => return Err(e),
    };
    let Ok(list) = rows.downcast::<PyList>() else {
        return Ok(None);
    };
    for row in list {
        let Ok(row) = row.downcast::<PyDict>() else {
            return Ok(None);
        };
        let get = |name: &str| row.call_method1("get", (name,));
        if get("scope")?.ne(scope)?
            || PyTuple::new(py, [get("symbol")?, get("period")?, get("mode")?])?.ne(key)?
        {
            return Ok(None);
        }
    }
    Ok(Some(rows))
}

fn wall_day<'py>(app: &Obj<'py>, now: &Obj<'py>, days: &Obj<'py>) -> PyResult<Obj<'py>> {
    now.sub(app.getattr("timedelta")?.call1((days,))?)
}

#[pyfunction]
pub fn prune_market_history(app: &Obj<'_>) -> PyResult<()> {
    let py = app.py();
    let now = app
        .getattr("datetime")?
        .call_method1("now", (app.getattr("ET")?,))?;
    let cutoff = |name: &str| -> PyResult<i64> {
        Ok(wall_day(app, &now, &app.getattr(name)?)?
            .call_method0("timestamp")?
            .extract::<f64>()? as i64)
    };
    let oldest = wall_day(app, &now, &2_i64.into_pyobject(py)?.into_any())?
        .call_method0("date")?
        .str()?
        .to_string();
    let browsed = app
        .getattr("time")?
        .call_method0("time")?
        .sub(app.getattr("BROWSED_CACHE_DAYS")?.mul(86400)?)?
        .extract()?;
    crate::history_lifecycle::prune_history(
        py,
        app.getattr("DB")?.extract()?,
        &oldest,
        browsed,
        cutoff("RETENTION_DAYS")?,
        cutoff("CN_VOLUME_HISTORY_DAYS")?,
        cutoff("DAILY_RETENTION_DAYS")?,
        cutoff("LONG_RETENTION_DAYS")?,
        &app.getattr("native_cache")?.getattr("database_error")?,
    )
}

#[pyfunction]
pub fn market_cache_info<'py>(app: &Obj<'py>, symbol: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let mut scopes = std::collections::HashMap::new();
    let order = pyo3::types::PySet::empty(py)?;
    let upper = if symbol.is_none() {
        String::new()
    } else {
        let upper = symbol.call_method0("upper")?;
        if !app
            .getattr("SYMBOL_RE")?
            .call_method1("fullmatch", (&upper,))?
            .is_truthy()?
        {
            return Err(crate::settings::http_error(py, 400, Some("股票代码无效")));
        }
        for period in app.getattr("PERIODS")?.try_iter()? {
            let period = period?;
            let scope = app.call_method1("scope_for", (symbol, &period))?;
            order.add(&scope)?;
            scopes.insert(period.extract::<String>()?, scope.extract::<String>()?);
        }
        upper.extract::<String>()?
    };
    let order = order
        .iter()
        .map(|item| item.extract::<String>())
        .collect::<PyResult<_>>()?;
    let (count, rows, bytes) = crate::history_lifecycle::history_status(
        py,
        app.getattr("DB")?.extract()?,
        &upper,
        scopes,
        order,
        &app.getattr("native_cache")?.getattr("database_error")?,
    )?;
    let result = PyDict::new(py);
    result.set_item("storage", "NAS SQLite")?;
    result.set_item("total_bars", count)?;
    result.set_item("bytes", bytes)?;
    for (name, key) in [
        ("intraday_retention_days", "RETENTION_DAYS"),
        ("daily_retention_days", "DAILY_RETENTION_DAYS"),
        ("long_retention_days", "LONG_RETENTION_DAYS"),
    ] {
        result.set_item(name, app.getattr(key)?)?;
    }
    result.set_item("series", rows)?;
    Ok(result)
}
