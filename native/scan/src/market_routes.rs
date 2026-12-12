//! Resolve the two markets before invoking any vendor method. Provider objects are host plugins.
use pyo3::{
    exceptions::{PyAttributeError, PyValueError},
    prelude::*,
    types::{PyDict, PyList, PyString},
};

pub(crate) fn attr<'py>(
    obj: &Bound<'py, PyAny>,
    name: &str,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    match obj.getattr(name) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.is_instance_of::<PyAttributeError>(obj.py()) => Ok(None),
        Err(e) => Err(e),
    }
}
fn checked_keys<'py>(
    value: &'py Bound<'py, PyAny>,
    allowed: &[&str],
    message: &str,
) -> PyResult<&'py Bound<'py, PyDict>> {
    let dict = value
        .downcast::<PyDict>()
        .map_err(|_| PyValueError::new_err(message.to_owned()))?;
    for (k, _) in dict {
        if !k
            .extract::<String>()
            .ok()
            .is_some_and(|s| allowed.contains(&s.as_str()))
        {
            return Err(PyValueError::new_err(message.to_owned()));
        }
    }
    Ok(dict)
}

#[pyfunction]
pub fn load_provider<'py>(setting: &str, opend: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    if setting == "opend" {
        return Ok(opend.clone());
    }
    let (module, factory) = setting.split_once(':').ok_or_else(|| {
        PyValueError::new_err("MARKET_DATA_PROVIDER 须为 opend 或 module:factory")
    })?;
    opend
        .py()
        .import("importlib")?
        .call_method1("import_module", (module,))?
        .getattr(factory)?
        .call0()
}

#[pyfunction]
pub fn market_of(value: &Bound<'_, PyAny>) -> PyResult<&'static str> {
    let upper = value.call_method0("upper")?.extract::<String>()?;
    if upper == "US" || upper.starts_with("US.") {
        Ok("US")
    } else if upper == "CN" || ["SH.", "SZ.", "BJ."].iter().any(|p| upper.starts_with(p)) {
        Ok("CN")
    } else {
        Err(PyValueError::new_err(format!("无法确定行情市场 {upper}")))
    }
}

#[pyfunction]
pub fn market_route_table<'py>(
    py: Python<'py>,
    default: &Bound<'py, PyAny>,
    basis: &Bound<'py, PyAny>,
    config: &Bound<'py, PyAny>,
    builtins: &Bound<'py, PyDict>,
    save: &Bound<'py, PyAny>,
    capabilities: Vec<String>,
    feed: &Bound<'py, PyAny>,
    loader: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let config = checked_keys(
        config,
        &["*", "US", "CN"],
        "MARKET_DATA_ROUTES 只接受 *, US, CN",
    )?;
    let mut keys: Vec<_> = capabilities.iter().map(String::as_str).collect();
    keys.extend(["default", "adjustment"]);
    for (_, value) in config {
        checked_keys(&value, &keys, "行情路由包含未知能力")?;
    }
    let routes = PyDict::new(py);
    let providers = PyDict::new(py);
    let identifiers = PyDict::new(py);
    for market in ["US", "CN"] {
        let settings = PyDict::new(py);
        for name in ["*", market] {
            if let Some(values) = config.get_item(name)? {
                settings.update(values.downcast::<PyDict>()?.as_mapping())?;
            }
        }
        let base = settings
            .get_item("default")?
            .unwrap_or_else(|| default.clone());
        let adjustment = settings
            .get_item("adjustment")?
            .unwrap_or_else(|| basis.clone());
        let market_routes = PyDict::new(py);
        for cap in &capabilities {
            let specific = settings.get_item(cap)?;
            let implicit = specific.is_none();
            let setting = specific.unwrap_or_else(|| base.clone());
            if !setting.is_instance_of::<PyString>() || !setting.is_truthy()? {
                return Err(PyValueError::new_err(
                    "行情路由需要数据源名称或 module:factory",
                ));
            }
            let mut provider = if let Some(v) = providers.get_item(&setting)? {
                v
            } else {
                let instance = match builtins.get_item(&setting)? {
                    Some(v) => v,
                    None => loader.call1((&setting, builtins.as_any().get_item("opend")?))?,
                };
                let id = instance.getattr("source_id")?;
                if identifiers.get_item(&id)?.is_some_and(|v| !v.is(&instance)) {
                    return Err(PyValueError::new_err(format!(
                        "数据源标识重复：{}",
                        id.str()?
                    )));
                }
                identifiers.set_item(id, &instance)?;
                providers.set_item(&setting, &instance)?;
                instance
            };
            if cap == "limit_pool"
                && market == "CN"
                && implicit
                && !attr(&provider, "limit_pool")?.is_some_and(|v| v.is_callable())
            {
                provider = builtins.as_any().get_item("eastmoney")?;
            }
            let kwargs = PyDict::new(py);
            kwargs.set_item("history", cap == "history")?;
            market_routes.set_item(
                cap,
                feed.call((provider, &adjustment, save), Some(&kwargs))?,
            )?;
        }
        routes.set_item(market, market_routes)?;
    }
    Ok(routes)
}

#[pyfunction]
pub fn market_identities<'py>(
    py: Python<'py>,
    routes: &Bound<'py, PyDict>,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    for (market, caps) in routes {
        let ids = PyDict::new(py);
        for (cap, feed) in caps.downcast::<PyDict>()? {
            ids.set_item(cap, feed.getattr("provider")?.getattr("source_id")?)?;
        }
        result.set_item(market, ids)?;
    }
    Ok(result)
}

#[pyfunction]
pub fn market_providers<'py>(
    py: Python<'py>,
    routes: &Bound<'py, PyDict>,
) -> PyResult<Bound<'py, PyList>> {
    let providers = PyDict::new(py);
    for (_, caps) in routes {
        for (_, feed) in caps.downcast::<PyDict>()? {
            let provider = feed.getattr("provider")?;
            providers.set_item(provider.getattr("source_id")?, provider)?;
        }
    }
    Ok(providers.values())
}

#[pyfunction]
pub fn market_batches<'py>(
    py: Python<'py>,
    resolve: &Bound<'py, PyAny>,
    symbols: &Bound<'py, PyAny>,
    capability: &str,
) -> PyResult<Bound<'py, PyList>> {
    let groups = PyDict::new(py);
    let unique = py
        .get_type::<PyDict>()
        .call_method1("fromkeys", (symbols,))?
        .downcast_into::<PyDict>()?;
    for (symbol, _) in unique {
        let feed = resolve.call1((&symbol, capability))?;
        let id = feed.getattr("provider")?.getattr("source_id")?;
        let codes = if let Some(c) = groups.get_item(&id)? {
            c.downcast_into::<PyList>()?
        } else {
            let v = PyList::empty(py);
            groups.set_item(id, &v)?;
            v
        };
        codes.append(symbol)?;
    }
    let result = PyList::empty(py);
    for (_, codes) in groups {
        result.append((resolve.call1((codes.get_item(0)?, capability))?, codes))?;
    }
    Ok(result)
}

#[pyfunction]
pub fn market_metadata<'py>(
    py: Python<'py>,
    history: &Bound<'py, PyAny>,
    live: &Bound<'py, PyAny>,
    symbol: &str,
    period: &Bound<'py, PyAny>,
    labels: &Bound<'py, PyDict>,
) -> PyResult<Bound<'py, PyDict>> {
    let h = history.getattr("provider")?;
    let l = live.getattr("provider")?;
    let basis = history.getattr("adjustment")?;
    let enabled = if let Some(bases) = attr(&l, "live_adjustments")? {
        bases.contains(&basis)?
    } else {
        false
    };
    let mut enabled = enabled && attr(&l, "subscribe_bars")?.is_some_and(|v| v.is_callable());
    let mut reason = String::new();
    if !enabled {
        reason = format!(
            "{} 未提供{}推送",
            l.getattr("source_id")?,
            labels.as_any().get_item(&basis)?
        );
    } else if !h.is(&l) {
        let profile = |p: &Bound<'py, PyAny>| -> PyResult<Bound<'py, PyAny>> {
            if let Some(map) = attr(p, "bar_profiles")? {
                map.call_method1("get", (&basis,))
            } else {
                Ok(py.None().into_bound(py))
            }
        };
        let hp = profile(&h)?;
        let lp = profile(&l)?;
        let mut compatible = hp.is_truthy()? && !hp.ne(lp)?;
        if compatible {
            let label = attr(&h, "bar_label")?.unwrap_or_else(|| py.None().into_bound(py));
            compatible = (label.eq("start")? || label.eq("end")?)
                && !h
                    .getattr("bar_label")?
                    .ne(attr(&l, "bar_label")?.unwrap_or_else(|| py.None().into_bound(py)))?;
        }
        if !compatible
            || (period.is_truthy()?
                && !history
                    .call_method1("time_label", (symbol, period))?
                    .eq(live.call_method1("time_label", (symbol, period))?)?)
        {
            enabled = false;
            reason = "历史与实时源的 K 线时间、复权或量价口径未确认兼容".into();
        }
    }
    let out = history
        .call_method0("metadata")?
        .downcast_into::<PyDict>()?
        .copy()?;
    out.set_item("live_provider", l.getattr("source_id")?)?;
    out.set_item("live_supported", enabled)?;
    out.set_item("live_reason", reason)?;
    Ok(out)
}

#[pyfunction]
pub fn market_batch_quotes<'py>(
    py: Python<'py>,
    groups: &Bound<'py, PyList>,
    symbols: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyList>, Py<PyAny>)> {
    let rows = PyDict::new(py);
    let mut stale = false.into_pyobject(py)?.to_owned().into_any();
    let merge = py.import("operator")?.getattr("ior")?;
    for pair in groups {
        let (feed, codes): (Bound<'_, PyAny>, Bound<'_, PyAny>) = pair.extract()?;
        let (batch, old): (Bound<'_, PyAny>, Bound<'_, PyAny>) =
            feed.call_method1("snapshots", (codes,))?.extract()?;
        for item in batch.try_iter()? {
            let row = item?;
            rows.set_item(row.get_item("symbol")?, row)?;
        }
        stale = merge.call1((stale, old))?;
    }
    let result = PyList::empty(py);
    let unique = py
        .get_type::<PyDict>()
        .call_method1("fromkeys", (symbols,))?
        .downcast_into::<PyDict>()?;
    for (symbol, _) in unique {
        if let Some(row) = rows.get_item(symbol)? {
            result.append(row)?;
        }
    }
    Ok((result, stale.unbind()))
}

#[pyfunction]
pub fn scan_market_sources<'py>(
    feed: &Bound<'py, PyAny>,
    market: &Bound<'py, PyAny>,
    raw: bool,
    select: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = feed.py();
    let sources = PyDict::new(py);
    if !feed.is_truthy()? {
        return Ok(sources);
    }
    let markets = if market.is_truthy()? {
        vec![market.clone()]
    } else {
        ["CN", "US"]
            .iter()
            .map(|m| PyString::new(py, m).into_any())
            .collect()
    };
    for scope in markets {
        let history = select.call1((feed, &scope, "history"))?;
        let values = PyDict::new(py);
        values.set_item(
            "history",
            history.getattr("provider")?.getattr("source_id")?,
        )?;
        values.set_item("adjustment", history.getattr("adjustment")?)?;
        for (key, cap) in [("live", "live"), ("calendar", "trading_days")] {
            values.set_item(
                key,
                select
                    .call1((feed, &scope, cap))?
                    .getattr("provider")?
                    .getattr("source_id")?,
            )?;
        }
        if raw {
            values.set_item("adjustment", "none")?;
        }
        if feed.hasattr("metadata")? {
            let read = || feed.call_method1("metadata", (&scope,));
            let meta = if raw
                && history
                    .getattr("provider")?
                    .getattr("adjustments")?
                    .contains("none")?
            {
                crate::python_db::with_manager(
                    &history.call_method1("using_adjustment", ("none",))?,
                    |_| read(),
                )?
            } else {
                read()?
            };
            for key in ["live_supported", "live_reason"] {
                if meta.contains(key)? {
                    values.set_item(key, meta.get_item(key)?)?;
                }
            }
        }
        sources.set_item(scope, values)?;
    }
    Ok(sources)
}

#[pyfunction]
pub fn scan_market_menu<'py>(sources: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
    let py = sources.py();
    let adjustments = pyo3::types::PySet::empty(py)?;
    for row in sources.call_method0("values")?.try_iter()? {
        adjustments.add(row?.get_item("adjustment")?.call_method0("upper")?)?;
    }
    let basis = match adjustments.len() {
        0 => py.None().into_bound(py),
        1 => adjustments.try_iter()?.next().unwrap()?,
        _ => PyString::new(py, "MIXED").into_any(),
    };
    let categories = PyDict::new(py);
    categories.set_item("CN", ["industry", "concept"])?;
    categories.set_item("US", ["industry", "concept", "theme", "etf"])?;
    let menu = PyDict::new(py);
    menu.set_item("markets", ["CN", "US"])?;
    menu.set_item("categories", categories)?;
    menu.set_item("market_sources", sources)?;
    menu.set_item("session", "regular")?;
    menu.set_item("adjustment", basis)?;
    Ok(menu)
}
