//! Commit a monitor's signal, delivery outbox entry and progress in one SQLite transaction.
use crate::{
    monitor_settings::{stop_monitor, validity_status},
    order_preview::get,
};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList},
};

fn initial_checkpoint(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let state = PyDict::new(py);
    state.set_item("time", 0)?;
    state.set_item("matched", false)?;
    state.set_item("confirmed", false)?;
    Ok(state)
}

fn same_plan(record: &Bound<'_, PyAny>, plan: &Bound<'_, PyAny>) -> PyResult<bool> {
    for (field, key) in [("plan_id", "id"), ("plan_version", "version")] {
        let expected = plan.get_item(key)?;
        if record
            .call_method1("get", (field, &expected))?
            .ne(expected)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

// A higher-period proof can align to multiple smaller decision bars.
// Deduplicate by the source proof when all matching rules are locked events.
// Mixed non-event matches retain their configured per-decision behavior.
fn proof_key(point: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
    let checks = get(point, "checks")?;
    if checks.is_none() {
        return Ok(None);
    }
    let mut keys = Vec::new();
    for check in checks.try_iter()? {
        let check = check?;
        if !get(&check, "ok")?.is_truthy()? {
            continue;
        }
        let code = get(&check, "locked_signal")?;
        if code.is_none() {
            return Ok(None);
        }
        keys.push(format!("{}:{}:{}", check.get_item("period")?, code, check.get_item("known_bar")?));
    }
    Ok((!keys.is_empty()).then(|| keys.join("/")))
}

struct SignalWriter<'a, 'py> {
    db: &'a Bound<'py, PyAny>,
    clock: &'a Bound<'py, PyAny>,
    dump: &'a Bound<'py, PyAny>,
    chart_url: &'a Bound<'py, PyAny>,
    queue: &'a Bound<'py, PyAny>,
}

impl<'py> SignalWriter<'_, 'py> {
    fn insert(
        &self,
        monitor: &Bound<'py, PyAny>,
        plan: &Bound<'py, PyAny>,
        row: &Bound<'py, PyAny>,
        point: &Bound<'py, PyAny>,
        detected: &Bound<'py, PyAny>,
        job: &Bound<'py, PyAny>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let py = row.py();
        let monitor_id = monitor.get_item("id")?;
        let plan_id = plan.get_item("id")?;
        let version = plan.get_item("version")?;
        let symbol = row.get_item("symbol")?;
        let period = row.get_item("period")?;
        let confirmed = point.get_item("confirmed")?;
        let identity = if let Some(proof) = proof_key(point)? {
            format!("{monitor_id}:{plan_id}:{version}:{symbol}:{period}:locked:{proof}")
        } else {
            format!("{monitor_id}:{plan_id}:{version}:{symbol}:{period}:{}:{confirmed}",
                point.get_item("time")?)
        };
        let event_id = py
            .import("hashlib")?
            .call_method1("sha256", (identity.as_bytes(),))?
            .call_method0("hexdigest")?;
        let event = PyDict::new(py);
        event.call_method1("update", (row,))?;
        event.call_method1("update", (point,))?;
        event.set_item("status", "matched")?;
        event.set_item("event_id", &event_id)?;
        event.set_item("monitor_id", &monitor_id)?;
        event.set_item("plan_id", plan_id)?;
        event.set_item("plan_version", version)?;
        event.set_item("conditions", plan.get_item("rules")?)?;
        let name = get(monitor, "name")?;
        event.set_item(
            "monitor_name",
            if name.is_truthy()? {
                name
            } else {
                get(plan, "name")?
            },
        )?;
        event.set_item("detected_at", detected)?;
        event.set_item(
            "confirmation",
            if confirmed.is_truthy()? {
                "confirmed"
            } else {
                "preview"
            },
        )?;
        let elapsed = self.clock.call0()?.sub(point.get_item("close_time")?)?;
        let threshold = monitor.get_item("interval_seconds")?.mul(2)?;
        let delayed = elapsed.gt(if threshold.gt(180)? {
            threshold
        } else {
            180_i32.into_pyobject(py)?.into_any()
        })?;
        event.set_item(
            "delivery_kind",
            if delayed { "delayed" } else { "realtime" },
        )?;
        event.set_item(
            "chart_url",
            self.chart_url
                .call1((&symbol, &period, get(row, "session_mode")?))?,
        )?;
        let inserted = self.db.call_method1("execute",("INSERT OR IGNORE INTO scan_events(event_id,monitor_id,symbol,payload) VALUES(?,?,?,?)",
            (&event_id,monitor_id,symbol,self.dump.call1((&event,))?)))?.getattr("rowcount")?.is_truthy()?;
        if !inserted {
            return Ok(None);
        }
        if job.is_truthy()? {
            let cursor = self
                .db
                .call_method1(
                    "execute",
                    (
                        "SELECT cursor FROM scan_events WHERE event_id=?",
                        (&event_id,),
                    ),
                )?
                .call_method0("fetchone")?
                .get_item(0)?;
            let skip = self.queue.call1((self.db, event, cursor))?;
            self.db.call_method1(
                "execute",
                (
                    "INSERT INTO scan_run_signals VALUES(?,?,?)",
                    (&event_id, job, skip),
                ),
            )?;
        }
        Ok(Some(event_id))
    }
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub fn scan_record_signals<'py>(
    py: Python<'py>,
    db: &Bound<'py, PyAny>,
    monitor: &Bound<'py, PyAny>,
    plan: &Bound<'py, PyAny>,
    row: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    coverage: &Bound<'py, PyAny>,
    interval: &Bound<'py, PyAny>,
    evaluated: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    feed: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    dump: &Bound<'py, PyAny>,
    chart_url: &Bound<'py, PyAny>,
    queue: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    let id = monitor.get_item("id")?;
    let disabled = || false.into_pyobject(py).unwrap().as_any().clone();
    if !db
        .call_method1(
            "execute",
            ("SELECT 1 FROM scan_deleted_monitors WHERE id=?", (&id,)),
        )?
        .call_method0("fetchone")?
        .is_none()
    {
        return Ok(disabled());
    }
    let stored = db
        .call_method1(
            "execute",
            ("SELECT payload FROM scan_monitors WHERE id=?", (&id,)),
        )?
        .call_method0("fetchone")?;
    let json = py.import("json")?;
    let mut current = None;
    let monitor = if stored.is_truthy()? {
        let persisted = json
            .call_method1("loads", (stored.get_item(0)?,))?
            .downcast_into::<PyDict>()?;
        if !persisted
            .call_method1("get", ("enabled", true))?
            .is_truthy()?
            || !same_plan(&persisted, plan)?
            || get(&persisted, "validity_revision")?.ne(get(monitor, "validity_revision")?)?
        {
            return Ok(disabled());
        }
        let merged = PyDict::new(py);
        merged.call_method1("update", (monitor,))?;
        merged.update(persisted.as_mapping())?;
        current = Some(persisted);
        merged.into_any()
    } else {
        monitor.clone()
    };
    if validity_status(&monitor, &clock.call0()?)? != "active" {
        return Ok(disabled());
    }
    let symbol = row.get_item("symbol")?;
    let period = row.get_item("period")?;
    let old = db
        .call_method1(
            "execute",
            (
                "SELECT payload FROM scan_checkpoints WHERE monitor_id=? AND symbol=? AND period=?",
                (&id, &symbol, &period),
            ),
        )?
        .call_method0("fetchone")?;
    let mut exists = old.is_truthy()?;
    let mut state = if exists {
        json.call_method1("loads", (old.get_item(0)?,))?
            .downcast_into::<PyDict>()?
    } else {
        initial_checkpoint(py)?
    };
    if state
        .call_method1("get", ("market_feed", ""))?
        .ne(feed.call0()?)?
        || !same_plan(&state, plan)?
    {
        exists = false;
        state = initial_checkpoint(py)?;
    }
    if exists {
        let start = if coverage.is_none() {
            values.get_item(0)?.get_item("time")?
        } else {
            coverage.clone()
        };
        let time = state.as_any().get_item("time")?;
        if start.gt(&time)? && time.is_truthy()? {
            return Err(PyValueError::new_err(
                "恢复检查点早于当前可用历史窗口；存在信号缺口，需要补充历史数据后重试",
            ));
        }
    }
    let prior = get(&state, "interval_window")?;
    let mut points = values.clone();
    if interval.is_truthy()?
        && prior.is_truthy()?
        && prior.get_item(1)?.le(interval.get_item(0)?)?
        && prior
            .get_item(1)?
            .gt(monitor.call_method1("get", ("interval_changed_at", 0))?)?
    {
        let recovered = PyList::empty(py);
        for point in evaluated.try_iter()? {
            let point = point?;
            if point.get_item("confirmed")?.is_truthy()?
                && prior.get_item(0)?.lt(point.get_item("close_time")?)?
                && point.get_item("close_time")?.le(prior.get_item(1)?)?
            {
                recovered.append(point)?;
            }
        }
        points = recovered.as_any().add(values)?;
    }
    if !exists && get(&monitor, "backfill")?.is_truthy()? {
        points = points.get_item(
            py.import("builtins")?
                .call_method1("slice", (-50, py.None()))?,
        )?;
    }
    let writer = SignalWriter {
        db,
        clock,
        dump,
        chart_url,
        queue,
    };
    let mut triggered = py.None().into_bound(py);
    let mut reason = "没有新的有效 K 线";
    for point in points.try_iter()? {
        let point = point?;
        if !point.get_item("valid")?.is_truthy()? {
            continue;
        }
        let stamp = point.get_item("time")?;
        let previous = state.as_any().get_item("time")?;
        if stamp.lt(&previous)?
            || (stamp.eq(&previous)? && get(&state, "confirmed")?.is_truthy()?)
        {
            continue;
        }
        let matched = point.get_item("match")?;
        let confirmed = point.get_item("confirmed")?;
        let close = point.get_item("close_time")?;
        let after_activation = close.ge(monitor.get_item("activated_at")?)?;
        let eligible = get(&monitor, "backfill")?.is_truthy()?
            || after_activation
            || (confirmed.is_truthy()? && close.eq(get(row, "review_close")?)?);
        let new_match = matched.is_truthy()?
            && (!state.as_any().get_item("matched")?.is_truthy()?
                || (get(&monitor, "event_mode")?.eq("each_bar")? && stamp.gt(&previous)?)
                || (stamp.eq(&previous)?
                    && confirmed.is_truthy()?
                    && !get(&state, "confirmed")?.is_truthy()?));
        reason = if !matched.is_truthy()? {
            "未满足监控条件"
        } else if !eligible {
            "信号早于监控启用时间"
        } else {
            "持续命中，未形成新的触发事件"
        };
        if eligible && new_match {
            let detected = clock.call0()?;
            if validity_status(&monitor, &detected)? != "active" {
                triggered = disabled();
                break;
            }
            if let Some(event_id) = writer.insert(&monitor, plan, row, &point, &detected, job)? {
                let validity = get(&monitor, "validity")?;
                if validity.is_truthy()? && get(&validity, "mode")?.eq("once")? {
                    triggered = point.clone();
                    if let Some(ref current) = current {
                        stop_monitor(current)?;
                        current.set_item("triggered_event_id", event_id)?;
                        current.set_item("triggered_at", &detected)?;
                        current.set_item("updated", &detected)?;
                        db.call_method1(
                            "execute",
                            (
                                "UPDATE scan_monitors SET payload=?,updated=? WHERE id=?",
                                (dump.call1((current,))?, detected, &id),
                            ),
                        )?;
                    }
                }
            }
        }
        state = PyDict::new(py);
        state.set_item("market_feed", feed.call0()?)?;
        state.set_item("time", stamp)?;
        state.set_item("matched", matched)?;
        state.set_item("confirmed", confirmed)?;
        state.set_item("plan_id", plan.get_item("id")?)?;
        state.set_item("plan_version", plan.get_item("version")?)?;
        if triggered.is_truthy()? {
            break;
        }
    }
    if job.is_truthy()? {
        row.set_item("signal_note", reason)?;
    }
    if interval.is_truthy()? {
        state.set_item("interval_window", interval)?;
        state.set_item("market_feed", feed.call0()?)?;
        state.set_item("plan_id", plan.get_item("id")?)?;
        state.set_item("plan_version", plan.get_item("version")?)?;
    }
    db.call_method1(
        "execute",
        (
            "INSERT OR REPLACE INTO scan_checkpoints VALUES(?,?,?,?)",
            (id, symbol, period, dump.call1((state,))?),
        ),
    )?;
    Ok(triggered)
}

#[pyfunction]
pub fn scan_finish_monitor(
    db: &Bound<'_, PyAny>,
    job: &Bound<'_, PyAny>,
    now: &Bound<'_, PyAny>,
    next_slot: &Bound<'_, PyAny>,
    dump: &Bound<'_, PyAny>,
) -> PyResult<()> {
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    let id = job.get_item("monitor_id")?;
    let row = db
        .call_method1(
            "execute",
            ("SELECT payload FROM scan_monitors WHERE id=?", (&id,)),
        )?
        .call_method0("fetchone")?;
    if !row.is_truthy()? {
        return Ok(());
    }
    let current = db
        .py()
        .import("json")?
        .call_method1("loads", (row.get_item(0)?,))?
        .downcast_into::<PyDict>()?;
    let status = job.get_item("status")?;
    current.set_item("last_job", job.get_item("id")?)?;
    current.set_item("last_run", now)?;
    current.set_item("last_status", &status)?;
    current.set_item("updated", now)?;
    let error = get(job, "error")?;
    if error.is_truthy()? {
        current.set_item("last_error", error)?;
    } else {
        let failed = get(job, "failures")?;
        if failed.is_truthy()? {
            current.set_item("last_error", format!("{} 个标的数据失败", failed.len()?))?;
        } else {
            current.set_item("last_error", db.py().None())?;
        }
    }
    if status.eq("completed")? {
        current.set_item("last_success", now)?;
    }
    let schedule = get(&current, "schedule")?;
    let next = if schedule.is_truthy()? {
        next_slot.call1((schedule, now, true))?
    } else {
        now.add(current.as_any().get_item("interval_seconds")?)?
    };
    current.set_item("next_run", next)?;
    if validity_status(&current, now)? != "active" {
        stop_monitor(&current)?;
    }
    db.call_method1(
        "execute",
        (
            "UPDATE scan_monitors SET payload=?,updated=? WHERE id=?",
            (dump.call1((current,))?, now, id),
        ),
    )?;
    Ok(())
}
