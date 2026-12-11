//! Resolve the signal audience and update bindings in the *caller's* monitor or
//! signal transaction. This also supports an embedded/in-memory SQLite owner.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PyString},
};

#[pyfunction]
pub fn notification_legacy_route(
    channel: &Bound<'_, PyAny>,
    monitor_id: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    Ok(channel
        .call_method1("get", ("all_monitors", false))?
        .is_truthy()?
        || channel.get_item("monitor_ids")?.contains(monitor_id)?)
}

#[pyfunction(signature=(channel,event,bindings=None,cursor=0))]
pub fn notification_subscribed(
    channel: &Bound<'_, PyAny>,
    event: &Bound<'_, PyAny>,
    bindings: Option<&Bound<'_, PyAny>>,
    cursor: i64,
) -> PyResult<bool> {
    if !channel.get_item("enabled")?.is_truthy()? {
        return Ok(false);
    }
    if let Some(bindings) = bindings {
        let binding = bindings.call_method1("get", (channel.get_item("id")?,))?;
        if binding.is_none() || binding.get_item("after")?.ge(cursor)? {
            return Ok(false);
        }
        if binding
            .call_method1("get", ("legacy_through", 0))?
            .lt(cursor)?
        {
            return Ok(true);
        }
        let confirmation = binding.call_method1("get", ("confirmation",))?;
        let actual = event.get_item("confirmation")?;
        return Ok(confirmation.eq("all")? || confirmation.eq(actual)?);
    }
    if !notification_legacy_route(channel, &event.get_item("monitor_id")?)? {
        return Ok(false);
    }
    let confirmation = channel.get_item("confirmation")?;
    let actual = event.get_item("confirmation")?;
    Ok(confirmation.eq("all")? || confirmation.eq(actual)?)
}

#[pyfunction]
pub fn notification_channel_configs<'py>(db: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyList>> {
    let exists = db
        .call_method1(
            "execute",
            ("SELECT 1 FROM sqlite_master WHERE type='table' AND name='notification_channels'",),
        )?
        .call_method0("fetchone")?;
    let channels = PyList::empty(db.py());
    if !exists.is_none() {
        let loads = db.py().import("json")?.getattr("loads")?;
        for row in db
            .call_method1(
                "execute",
                ("SELECT payload FROM notification_channels ORDER BY rowid",),
            )?
            .try_iter()?
        {
            channels.append(loads.call1((row?.get_item(0)?,))?)?;
        }
    }
    Ok(channels)
}

#[pyfunction]
pub fn notification_queue_signal(
    db: &Bound<'_, PyAny>,
    event: &Bound<'_, PyAny>,
    cursor: i64,
    format: &Bound<'_, PyAny>,
    enqueue: &Bound<'_, PyAny>,
) -> PyResult<&'static str> {
    let monitor_id = event.get_item("monitor_id")?;
    let row = db
        .call_method1(
            "execute",
            (
                "SELECT bindings FROM monitor_push_routes WHERE monitor_id=?",
                (&monitor_id,),
            ),
        )?
        .call_method0("fetchone")?;
    let binding = if row.is_none() {
        None
    } else {
        let decoded = db
            .py()
            .import("json")?
            .call_method1("loads", (row.get_item(0)?,))?;
        (!decoded.is_none()).then_some(decoded)
    };
    let mut bound = false;
    let mut enabled = false;
    let mut targets = Vec::new();
    for channel in notification_channel_configs(db)?.iter() {
        let matched = if let Some(ref binding) = binding {
            binding.contains(channel.get_item("id")?)?
        } else {
            notification_legacy_route(&channel, &monitor_id)?
        };
        if !matched {
            continue;
        }
        bound = true;
        if !channel.get_item("enabled")?.is_truthy()? {
            continue;
        }
        enabled = true;
        if notification_subscribed(&channel, event, binding.as_ref(), cursor)? {
            targets.push(channel.get_item("id")?);
        }
    }
    if !bound {
        return Ok("本监控没有绑定推送方案");
    }
    if !enabled {
        return Ok("绑定的推送方案均已停用");
    }
    if targets.is_empty() {
        return Ok("信号类型未满足推送方案的确认条件");
    }
    let message = format.call1((event,))?;
    let event_id = event.get_item("event_id")?;
    for id in targets {
        enqueue.call1((db, id, &event_id, &message))?;
    }
    Ok("")
}

#[pyfunction]
pub fn notification_set_routes(
    db: &Bound<'_, PyAny>,
    monitor_id: &str,
    ids: &Bound<'_, PyAny>,
    monitor: &Bound<'_, PyAny>,
    clock: &Bound<'_, PyAny>,
    start_message: &Bound<'_, PyAny>,
    enqueue: &Bound<'_, PyAny>,
) -> PyResult<usize> {
    let invalid = || PyValueError::new_err("推送方案列表无效");
    let ids = ids.downcast::<PyList>().map_err(|_| invalid())?;
    if ids.len() > 100 || ids.iter().any(|id| !id.is_instance_of::<PyString>()) {
        return Err(invalid());
    }
    let py = db.py();
    let configs = PyDict::new(py);
    for channel in notification_channel_configs(db)?.iter() {
        configs.set_item(channel.get_item("id")?, channel)?;
    }
    for id in ids.iter() {
        if !configs.contains(id)? {
            return Err(PyValueError::new_err("推送方案已删除，请重新选择"));
        }
    }
    let json = py.import("json")?;
    let record = db
        .call_method1(
            "execute",
            (
                "SELECT bindings FROM monitor_push_routes WHERE monitor_id=?",
                (monitor_id,),
            ),
        )?
        .call_method0("fetchone")?;
    let previous = if record.is_none() {
        PyDict::new(py).into_any()
    } else {
        json.call_method1("loads", (record.get_item(0)?,))?
    };
    let cursor = db
        .call_method1(
            "execute",
            ("SELECT coalesce(max(cursor),0) FROM scan_events",),
        )?
        .call_method0("fetchone")?
        .get_item(0)?;
    let bindings = PyDict::new(py);
    let ident = PyString::new(py, monitor_id).into_any();
    for id in ids.iter() {
        if bindings.contains(&id)? {
            continue;
        }
        if previous.contains(&id)? {
            bindings.set_item(&id, previous.get_item(&id)?)?;
            continue;
        }
        let rule = PyDict::new(py);
        let channel = configs.as_any().get_item(&id)?;
        if record.is_none() && notification_legacy_route(&channel, &ident)? {
            rule.set_item("after", 0)?;
            rule.set_item("legacy_through", &cursor)?;
            rule.set_item("confirmation", channel.get_item("confirmation")?)?;
        } else {
            rule.set_item("after", &cursor)?;
        }
        bindings.set_item(id, rule)?;
    }
    let raw = json.call_method1("dumps", (&bindings,))?;
    db.call_method1(
        "execute",
        (
            "INSERT OR REPLACE INTO monitor_push_routes VALUES(?,?)",
            (monitor_id, &raw),
        ),
    )?;
    let event_id = format!("started:{monitor_id}");
    if !configs.is_empty() {
        db.call_method1(
            "execute",
            (
                "UPDATE notification_outbox SET status='cancelled',updated=?
            WHERE status IN ('pending','retry') AND channel_id NOT IN (SELECT key FROM json_each(?))
            AND (event_id=? OR event_id IN (SELECT event_id FROM scan_events WHERE monitor_id=?))",
                (clock.call0()?, &raw, &event_id, monitor_id),
            ),
        )?;
    }
    let mut started = 0;
    if monitor.is_truthy()? && monitor.get_item("enabled")?.is_truthy()? {
        for (id, _) in bindings.iter() {
            if configs
                .as_any()
                .get_item(&id)?
                .get_item("enabled")?
                .is_truthy()?
            {
                enqueue.call1((db, id, &event_id, start_message.call1((monitor,))?))?;
                started += 1;
            }
        }
    }
    Ok(started)
}
