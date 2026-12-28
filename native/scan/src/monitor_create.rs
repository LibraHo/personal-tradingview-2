//! Create group monitors and stock watches together with their frozen plan and notification bindings.
use crate::{
    monitor_edits::{conflict, record},
    monitor_settings::{normalize_validity, validate_schedule, validate_windows},
};
use nas_market_storage::scan_scope::radar_symbol;
use nas_market_trading::request_id;
use nas_market_trading::sha256_hex;
use pyo3::{
    exceptions::{PyKeyError, PyValueError},
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString},
};

#[pyfunction]
pub fn scan_monitor_record<'py>(
    plan: &Bound<'py, PyAny>,
    body: &Bound<'py, PyAny>,
    uid: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = body.py();
    let get = |k: &str| body.call_method1("get", (k,));
    let interval = body.call_method1("get", ("interval_seconds", 120))?;
    let schedule = validate_schedule(py, &get("schedule")?)?;
    if !interval.is_exact_instance_of::<PyInt>() || interval.lt(30)? || interval.gt(86400)? {
        return Err(PyValueError::new_err("扫描间隔须为 30–86400 秒"));
    }
    let mode = body.call_method1("get", ("event_mode", "on_enter"))?;
    if !mode.eq("on_enter")? && !mode.eq("each_bar")? {
        return Err(PyValueError::new_err("事件模式无效"));
    }
    let m = PyDict::new(py);
    m.set_item("event_mode", mode)?;
    m.set_item("id", uid.call0()?)?;
    m.set_item("plan_id", plan.get_item("id")?)?;
    m.set_item("plan_version", plan.get_item("version")?)?;
    m.set_item("plan", plan)?;
    m.set_item(
        "name",
        body.call_method1("get", ("name", plan.call_method1("get", ("name", "监控"))?))?,
    )?;
    m.set_item("interval_seconds", interval)?;
    m.set_item(
        "follow_watchlists",
        body.call_method1("get", ("follow_watchlists", true))?,
    )?;
    m.set_item("backfill", body.call_method1("get", ("backfill", false))?)?;
    m.set_item(
        "session_windows",
        validate_windows(py, &get("session_windows")?)?,
    )?;
    m.set_item("schedule", schedule)?;
    m.set_item(
        "trading_only",
        body.call_method1("get", ("trading_only", true))?,
    )?;
    m.set_item("enabled", body.call_method1("get", ("enabled", true))?)?;
    let activated = clock.call0()?;
    m.set_item("activated_at", &activated)?;
    m.set_item("next_run", 0)?;
    m.set_item(
        "validity",
        normalize_validity(py, &get("validity")?, Some(&activated))?,
    )?;
    Ok(m)
}

fn sorted_ids<'py>(ids: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    let builtins = ids.py().import("builtins")?;
    builtins.call_method1("sorted", (builtins.call_method1("set", (ids,))?,))
}
fn existing<'py>(
    db: &Bound<'py, PyAny>,
    id: &Bound<'py, PyAny>,
    digest: &str,
    stock: bool,
    conflicts: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let deleted = db
        .call_method1(
            "execute",
            ("SELECT 1 FROM scan_deleted_monitors WHERE id=?", (id,)),
        )?
        .call_method0("fetchone")?;
    if !deleted.is_none() {
        return Err(conflict(
            conflicts,
            if stock {
                "此请求创建的盯盘任务已删除，请重新新增监控"
            } else {
                "此请求创建的监控已删除，请重新新增监控"
            },
        )?);
    }
    let result = record(db, "SELECT payload FROM scan_monitors WHERE id=?", id)?;
    if let Some(ref row) = result {
        if !row
            .as_any()
            .call_method1("get", ("request_digest",))?
            .eq(digest)?
        {
            return Err(conflict(
                conflicts,
                if stock {
                    "此请求已用于另一组盯盘条件"
                } else {
                    "此请求已用于另一组监控配置"
                },
            )?);
        }
    }
    Ok(result)
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub fn scan_monitor_create<'py>(
    db: &Bound<'py, PyAny>,
    body: &Bound<'py, PyDict>,
    stock: bool,
    uid: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    dump: &Bound<'py, PyAny>,
    routes: &Bound<'py, PyAny>,
    validate: &Bound<'py, PyAny>,
    conflicts: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = db.py();
    let b = body.as_any();
    let get = |key: &str| b.call_method1("get", (key,));
    let ids = get("push_channel_ids")?;
    let drawing = if stock {
        get("drawing_id")?.extract::<Option<String>>()?
    } else {
        None
    };
    let mut plan = None;
    let mut symbol = String::new();
    let receipt = if stock {
        symbol = b.get_item("symbol")?.extract()?;
        if !radar_symbol(&symbol, true) {
            return Err(PyValueError::new_err("标的代码无效"));
        }
        let scope = PyDict::new(py);
        scope.set_item("kind", "symbols")?;
        scope.set_item("symbols", PyList::new(py, [&symbol])?)?;
        scope.set_item(
            "market",
            if symbol.starts_with("US.") {
                "US"
            } else {
                "CN"
            },
        )?;
        scope.set_item("selection", "watch")?;
        let config = b.get_item("plan")?.downcast_into::<PyDict>()?.copy()?;
        config.set_item("scope", scope)?;
        let stock_plan = validate.call1((config,))?;
        let fingerprint = PyList::new(
            py,
            [
                stock_plan.clone(),
                b.get_item("event_mode")?,
                b.get_item("interval_seconds")?,
            ],
        )?;
        if let Some(key) = &drawing {
            fingerprint.append(key)?;
        }
        if !ids.is_none() {
            fingerprint.append(sorted_ids(&ids)?)?;
        }
        if get("session_windows")?.is_truthy()? || get("schedule")?.is_truthy()? {
            let extra = PyDict::new(py);
            extra.set_item(
                "session_windows",
                validate_windows(py, &get("session_windows")?)?,
            )?;
            extra.set_item("schedule", validate_schedule(py, &get("schedule")?)?)?;
            fingerprint.append(extra)?;
        }
        let validity = normalize_validity(py, &get("validity")?, None)?;
        if !validity.as_any().get_item("mode")?.eq("always")? {
            fingerprint.append(validity)?;
        }
        let serialized: String = dump.call1((fingerprint,))?.extract()?;
        plan = Some(stock_plan);
        Some((
            request_id(
                "stock-watch",
                &b.get_item("request_id")?.extract::<String>()?,
            ),
            sha256_hex(serialized.as_bytes()),
        ))
    } else if get("request_id")?.is_truthy()? {
        let id = request_id(
            "group-monitor",
            &b.get_item("request_id")?.extract::<String>()?,
        );
        let parameters = body.copy()?;
        parameters.del_item("request_id")?;
        if normalize_validity(py, &get("validity")?, None)?
            .as_any()
            .get_item("mode")?
            .eq("always")?
        {
            parameters.call_method1("pop", ("validity", py.None()))?;
        }
        if !ids.is_none() {
            parameters.set_item("push_channel_ids", sorted_ids(&ids)?)?;
        }
        let kwargs = PyDict::new(py);
        kwargs.set_item("sort_keys", true)?;
        kwargs.set_item("ensure_ascii", false)?;
        let serialized: String = py
            .import("json")?
            .getattr("dumps")?
            .call((parameters,), Some(&kwargs))?
            .extract()?;
        Some((id, sha256_hex(serialized.as_bytes())))
    } else {
        None
    };
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    if let Some((id, digest)) = &receipt {
        if let Some(found) = existing(db, PyString::new(py, id).as_any(), digest, stock, conflicts)?
        {
            return Ok(found);
        }
    }
    if let (Some(key), Some(p)) = (&drawing, &plan) {
        verify_line(db, p, &symbol, key)?;
    }
    let (monitor, now) = if let Some(plan) = &plan {
        let now = clock.call0()?;
        plan.set_item("id", uid.call0()?)?;
        plan.set_item("version", 1)?;
        plan.set_item("updated", &now)?;
        let attributes = body.copy()?;
        attributes.set_item("follow_watchlists", false)?;
        attributes.set_item(
            "name",
            format!(
                "{} · {}",
                symbol,
                plan.get_item("name")?.extract::<String>()?
            ),
        )?;
        (
            scan_monitor_record(plan, attributes.as_any(), uid, clock)?,
            now,
        )
    } else {
        let plan_id = b.get_item("plan_id")?;
        let saved = record(db, "SELECT payload FROM scan_plans WHERE id=?", &plan_id)?
            .ok_or_else(|| PyKeyError::new_err(plan_id.unbind()))?;
        let monitor = scan_monitor_record(saved.as_any(), b, uid, clock)?;
        // V1 group records persist updated before adding their optional request digest.
        monitor.set_item("updated", clock.call0()?)?;
        let now = monitor.as_any().get_item("updated")?;
        (monitor, now)
    };
    if let Some((id, digest)) = receipt {
        monitor.set_item("id", id)?;
        monitor.set_item("request_digest", digest)?;
    }
    if let Some(key) = drawing {
        monitor.set_item("drawing_id", key)?;
    }
    monitor.set_item("updated", &now)?;
    let id = monitor.as_any().get_item("id")?;
    if !ids.is_none() {
        let kwargs = PyDict::new(py);
        kwargs.set_item("new_monitor", &monitor)?;
        monitor.set_item(
            "start_notice_channels",
            routes.call((db, &id, ids), Some(&kwargs))?,
        )?;
    }
    if let Some(plan) = plan {
        db.call_method1(
            "execute",
            (
                "INSERT INTO scan_plans VALUES(?,?,?,?)",
                (plan.get_item("id")?, 1, dump.call1((&plan,))?, &now),
            ),
        )?;
    }
    db.call_method1(
        "execute",
        (
            "INSERT INTO scan_monitors VALUES(?,?,?)",
            (id, dump.call1((&monitor,))?, now),
        ),
    )?;
    Ok(monitor)
}

fn verify_line(
    db: &Bound<'_, PyAny>,
    plan: &Bound<'_, PyAny>,
    symbol: &str,
    key: &str,
) -> PyResult<()> {
    let invalid = || PyValueError::new_err("画线已变化或尚未同步到 NAS，请稍后重新打开提醒");
    let rules = plan.get_item("rules")?;
    let periods = plan.get_item("periods")?;
    if rules.len()? != 1 || periods.len()? != 1 {
        return Err(invalid());
    }
    let period = periods.get_item(0)?.extract::<String>()?;
    let rule = rules.get_item(0)?;
    let left = rule.get_item("left")?;
    let right = rule.get_item("right")?;
    let frame = rule.call_method1("get", ("period",))?;
    if !left.get_item("name")?.eq("PRICE")?
        || !left.call_method1("get", ("line",))?.eq("close")?
        || !matches!(
            rule.get_item("op")?.extract::<String>()?.as_str(),
            "cross_above" | "cross_below"
        )
        || (frame.is_truthy()? && !frame.eq(&period)?)
        || !rule
            .call_method1("get", ("temporal", "current"))?
            .eq("current")?
        || !rule.call_method1("get", ("offset", 0))?.eq(0)?
        || !plan.call_method1("get", ("lookback", 1))?.eq(1)?
    {
        return Err(invalid());
    }
    for operand in [&left, &right] {
        if !operand.call_method1("get", ("offset", 0))?.eq(0)?
            || !operand.call_method1("get", ("scale", 1))?.eq(1)?
        {
            return Err(invalid());
        }
    }
    let trend = right.get_item("name")?.eq("TREND")?;
    if !trend && !right.get_item("name")?.eq("NUMBER")? {
        return Err(invalid());
    }
    let raw = db
        .call_method1(
            "execute",
            ("SELECT value FROM settings WHERE key='workspace'",),
        )?
        .call_method0("fetchone")?;
    if raw.is_none() {
        return Err(invalid());
    }
    let workspace =
        serde_json::from_str(&raw.get_item(0)?.extract::<String>()?).map_err(|_| invalid())?;
    let operand = nas_market_settings::line_watch::operand(&workspace, symbol, &period, key, trend)
        .ok_or_else(invalid)?;
    let field = if trend { "params" } else { "value" };
    if !db
        .py()
        .import("json")?
        .call_method1("loads", (operand[field].to_string(),))?
        .eq(right.get_item(field)?)?
    {
        return Err(invalid());
    }
    let duplicate=db.call_method1("execute",("SELECT 1 FROM scan_monitors WHERE json_extract(payload,'$.drawing_id')=? AND json_extract(payload,'$.plan.scope.symbols[0]')=? AND json_extract(payload,'$.plan.periods[0]')=? AND json_extract(payload,'$.plan.rules[0].right.name')=?", (key,symbol,period,right.get_item("name")?)))?.call_method0("fetchone")?;
    if !duplicate.is_none() {
        return Err(PyValueError::new_err("此画线已设置提醒，请重新打开后管理"));
    }
    Ok(())
}
