//! Freeze the user's watchlists and effective indicator operands at scan submission.
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySet, PyTuple},
};

fn get<'py>(value: &Bound<'py, PyAny>, key: &str) -> PyResult<Bound<'py, PyAny>> {
    value.call_method1("get", (key,))
}
fn list<'py>(value: &Bound<'py, PyAny>, key: &str) -> PyResult<Bound<'py, PyAny>> {
    value.call_method1("get", (key, PyList::empty(value.py())))
}
fn dict<'py>(value: &Bound<'py, PyAny>, key: &str) -> PyResult<Bound<'py, PyAny>> {
    value.call_method1("get", (key, PyDict::new(value.py())))
}
fn deepcopy<'py>(value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    value
        .py()
        .import("copy")?
        .call_method1("deepcopy", (value,))
}
fn selected_keys<'py>(obj: &Bound<'py, PyAny>, fields: &[&str]) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(obj.py());
    for key in fields {
        out.set_item(*key, obj.get_item(*key)?)?;
    }
    Ok(out)
}
fn sorted_unique<'py>(values: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    let builtin = values.py().import("builtins")?;
    builtin.call_method1("sorted", (builtin.call_method1("set", (values,))?,))
}
fn effective_rule(rule: &Bound<'_, PyAny>) -> PyResult<()> {
    rule.call_method1("setdefault", ("offset", 0))?;
    rule.call_method1("setdefault", ("temporal", "current"))?;
    rule.call_method1("setdefault", ("window", 1))?;
    rule.call_method1("setdefault", ("min_count", 1))?;
    rule.call_method1("setdefault", ("max_count", rule.py().None()))?;
    rule.call_method1("setdefault", ("period", rule.py().None()))?;
    Ok(())
}

#[pyfunction]
pub fn scan_execution_plan<'py>(
    plan: &Bound<'py, PyDict>,
    defaults: &Bound<'py, PyDict>,
    indicators: &Bound<'py, PyAny>,
    revision: &str,
) -> PyResult<Bound<'py, PyAny>> {
    let result = deepcopy(plan.as_any())?;
    result.call_method1("setdefault", ("join", "all"))?;
    result.call_method1("setdefault", ("lookback", 1))?;
    result.call_method1("setdefault", ("live", true))?;
    for rule in result.get_item("rules")?.try_iter()? {
        let rule = rule?;
        effective_rule(&rule)?;
        for side in ["left", "right"] {
            let op = rule.get_item(side)?;
            op.call_method1("setdefault", ("offset", 0))?;
            op.call_method1("setdefault", ("scale", 1))?;
            let name = op.get_item("name")?;
            let params = match defaults.get_item(&name)? {
                Some(p) => p.downcast_into::<PyDict>()?.copy()?,
                None => PyDict::new(plan.py()),
            };
            let overrides = dict(&op, "params")?;
            params.call_method1("update", (overrides,))?;
            op.set_item("params", params)?;
            if indicators.contains(name)? {
                op.set_item("formula_revision", revision)?;
            }
        }
    }
    Ok(result)
}

fn workspace_groups<'py>(
    scope: &Bound<'py, PyAny>,
    workspace: &Bound<'py, PyAny>,
    mut visit: impl FnMut(&Bound<'py, PyAny>, &Bound<'py, PyAny>, &Bound<'py, PyAny>) -> PyResult<()>,
) -> PyResult<()> {
    let market = get(scope, "market")?;
    let old = PyDict::new(scope.py());
    old.set_item("US", workspace)?;
    let areas = workspace.call_method1("get", ("markets", old))?;
    for item in areas.call_method0("items")?.try_iter()? {
        let item = item?;
        let area = item.get_item(0)?;
        if market.is_truthy()? && !market.eq(&area)? {
            continue;
        }
        for g in list(&item.get_item(1)?, "groups")?.try_iter()? {
            let group = g?;
            let id = area.add(":")?.add(group.get_item("id")?)?;
            visit(&area, &id, &group)?;
        }
    }
    Ok(())
}

#[pyfunction]
pub fn scan_scope_snapshot<'py>(
    scope: &Bound<'py, PyAny>,
    workspace: &Bound<'py, PyAny>,
    monitor: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = scope.py();
    let kind = scope.call_method1("get", ("kind", "all"))?;
    let market = get(scope, "market")?;
    let snapshot = PyDict::new(py);
    let selected = PyList::empty(py);
    let excluded = PyList::empty(py);
    let missing = PyList::empty(py);
    let empty = PyList::empty(py);
    let frozen = monitor.is_truthy()? && !get(monitor, "targets")?.is_none();
    if frozen {
        let old = get(monitor, "scope_snapshot")?;
        if old.is_truthy()? {
            return deepcopy(&old);
        }
    }
    let all_ids = PySet::empty(py)?;
    let wanted = list(scope, "groups")?;
    if !frozen {
        workspace_groups(scope, workspace, |area, id, group| {
            all_ids.add(id)?;
            let info = PyDict::new(py);
            let symbols = PyList::empty(py);
            let codes = PySet::empty(py)?;
            for s in list(group, "symbols")?.try_iter()? {
                let code = s?;
                if market.is_truthy()? {
                    let keep = if market.eq("US")? {
                        code.call_method1("startswith", ("US.",))?
                    } else {
                        code.call_method1("startswith", (("SH.", "SZ."),))?
                    };
                    if !keep.is_truthy()? {
                        continue;
                    }
                }
                codes.add(&code)?;
                symbols.append(code)?;
            }
            info.set_item("id", id)?;
            info.set_item("name", group.get_item("name")?)?;
            info.set_item("market", area)?;
            info.set_item("symbols", symbols)?;
            info.set_item("symbol_count", codes.len())?;
            let include = if kind.eq("all")? {
                true
            } else if kind.eq("groups")? {
                wanted.contains(id)?
            } else if kind.eq("favorites")? {
                id.call_method1("endswith", (":radar-favorites",))?
                    .is_truthy()?
            } else if kind.eq("symbols")? || kind.eq("members")? {
                !codes
                    .call_method1("isdisjoint", (list(scope, "symbols")?,))?
                    .is_truthy()?
            } else {
                false
            };
            if include {
                if codes.is_empty() {
                    empty.append(id)?;
                }
                selected.append(info)?;
            } else {
                excluded.append(selected_keys(
                    info.as_any(),
                    &["id", "name", "market", "symbol_count"],
                )?)?;
            }
            Ok(())
        })?;
        if kind.eq("groups")? {
            for id in wanted.try_iter()? {
                let id = id?;
                if !all_ids.contains(&id)? {
                    missing.append(id)?;
                }
            }
        }
    }
    snapshot.set_item("captured_at", clock.call0()?)?;
    snapshot.set_item(
        "basis",
        if frozen {
            "legacy_fixed_targets"
        } else {
            "submission_watchlists"
        },
    )?;
    snapshot.set_item("kind", kind)?;
    snapshot.set_item("market", market)?;
    snapshot.set_item("selected_groups", selected)?;
    snapshot.set_item("excluded_groups", excluded)?;
    snapshot.set_item("missing_groups", missing)?;
    snapshot.set_item("empty_groups", empty)?;
    if frozen {
        let names = PySet::empty(py)?;
        for row in monitor.get_item("targets")?.try_iter()? {
            for name in list(&row?, "groups")?.try_iter()? {
                names.add(name?)?;
            }
        }
        snapshot.set_item("target_groups", sorted_unique(names.as_any())?)?;
    } else {
        snapshot.set_item("requested_symbols", deepcopy(&list(scope, "symbols")?)?)?;
    }
    Ok(snapshot.into_any())
}

#[pyfunction]
pub fn scan_scope_summary<'py>(
    snapshot: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    if !snapshot.is_truthy()? {
        return Ok(None);
    }
    let out = selected_keys(snapshot, &["kind", "basis"])?;
    for key in ["selected_groups", "excluded_groups"] {
        let names = PyList::empty(snapshot.py());
        for g in snapshot.get_item(key)?.try_iter()? {
            names.append(g?.get_item("name")?)?;
        }
        out.set_item(key, names)?;
    }
    for key in ["missing_groups", "empty_groups"] {
        out.set_item(key, snapshot.get_item(key)?)?;
    }
    Ok(Some(out))
}

#[pyfunction]
pub fn scan_job_summary<'py>(job: &Bound<'py, PyDict>) -> PyResult<Bound<'py, PyDict>> {
    let value = job.copy()?;
    for key in [
        "plan",
        "execution_plan",
        "scope_snapshot",
        "results",
        "targets",
        "monitor_snapshot",
        "failures",
    ] {
        value.call_method1("pop", (key, job.py().None()))?;
    }
    let plan = dict(job.as_any(), "plan")?;
    value.set_item("plan_name", get(&plan, "name")?)?;
    value.set_item("plan_version", get(&plan, "version")?)?;
    value.set_item("market", get(&dict(&plan, "scope")?, "market")?)?;
    value.set_item("live", get(&plan, "live")?)?;
    value.set_item("condition_count", list(&plan, "rules")?.len()?)?;
    value.set_item("failure_count", list(job.as_any(), "failures")?.len()?)?;
    Ok(value)
}

/// Build the canonical object before the legacy Python JSON number and string encoder is applied.
#[pyfunction]
pub fn scan_fingerprint<'py>(
    plan: &Bound<'py, PyAny>,
    scope: &Bound<'py, PyDict>,
    workspace: &Bound<'py, PyAny>,
    feed: &Bound<'py, PyAny>,
    timing: &Bound<'py, PyAny>,
    legacy: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let py = plan.py();
    for key in ["groups", "symbols"] {
        if let Some(v) = scope.get_item(key)? {
            scope.set_item(key, sorted_unique(&v)?)?;
        }
    }
    scope.call_method1("pop", ("selection", py.None()))?;
    let mut version = py.None().into_bound(py);
    let scope_kind = scope.as_any().call_method1("get", ("kind", "all"))?;
    if scope_kind.eq("all")? || scope_kind.eq("groups")? || scope_kind.eq("favorites")? {
        let symbols = PyList::empty(py);
        let kind = get(scope.as_any(), "kind")?;
        workspace_groups(scope.as_any(), workspace, |_, id, group| {
            if kind.eq("groups")? && !list(scope.as_any(), "groups")?.contains(id)? {
                return Ok(());
            }
            if kind.eq("favorites")? && !group.get_item("id")?.eq("radar-favorites")? {
                return Ok(());
            }
            symbols.call_method1("extend", (list(group, "symbols")?,))?;
            Ok(())
        })?;
        version = sorted_unique(symbols.as_any())?;
    }
    let rules = PyList::empty(py);
    for r in plan.get_item("rules")?.try_iter()? {
        let rule = r?.downcast_into::<PyDict>()?;
        let normalized = rule.copy()?;
        normalized.call_method1("pop", ("name", py.None()))?;
        effective_rule(normalized.as_any())?;
        for side in ["left", "right"] {
            let op = PyDict::new(py);
            op.set_item("line", "")?;
            op.set_item("params", PyDict::new(py))?;
            op.set_item("value", 6)?;
            op.set_item("scale", 1)?;
            op.set_item("offset", 0)?;
            op.call_method1("update", (rule.as_any().get_item(side)?,))?;
            normalized.set_item(side, op)?;
        }
        rules.append(normalized)?;
    }
    let content = PyDict::new(py);
    content.set_item("market_feed", feed)?;
    content.set_item("rules", rules)?;
    content.set_item("scope", scope)?;
    content.set_item("scope_version", version)?;
    content.set_item("periods", sorted_unique(&plan.get_item("periods")?)?)?;
    content.set_item("join", plan.call_method1("get", ("join", "all"))?)?;
    content.set_item("lookback", plan.call_method1("get", ("lookback", 1))?)?;
    content.set_item("live", plan.call_method1("get", ("live", true))?)?;
    if !legacy && !timing.eq(1)? {
        content.set_item("timing_version", timing)?;
    }
    Ok(content)
}

#[pyfunction]
pub fn scan_timing_version(plan: &Bound<'_, PyAny>, lines: &Bound<'_, PyTuple>) -> PyResult<u8> {
    let periods = plan
        .py()
        .import("builtins")?
        .call_method1("set", (plan.get_item("periods")?,))?;
    let mut raw = false;
    let mut structure = false;
    for rule in plan.get_item("rules")?.try_iter()? {
        let rule = rule?;
        let period = get(&rule, "period")?;
        if period.is_truthy()? {
            periods.call_method1("add", (period,))?;
        }
        for side in ["left", "right"] {
            let op = rule.get_item(side)?;
            let name = op.get_item("name")?;
            raw |= name.eq("CHIEF_RESONANCE")? || name.eq("CHIEF_RESONANCE_PANE")?;
            structure |= name.eq("MACD")? && lines.contains(get(&op, "line")?)?;
        }
    }
    let mut version = 9;
    for period in periods.try_iter()? {
        if period?.call_method1("endswith", ("m",))?.is_truthy()? {
            version += 1;
            break;
        }
    }
    Ok(version + 2 * u8::from(raw) + 4 * u8::from(structure))
}

#[pyfunction]
pub fn scan_queued_job<'py>(
    id: &str,
    plan: &Bound<'py, PyAny>,
    monitor: &Bound<'py, PyAny>,
    parent: &Bound<'py, PyAny>,
    schedule: &Bound<'py, PyAny>,
    fingerprint: &Bound<'py, PyAny>,
    now: &Bound<'py, PyAny>,
    source: &Bound<'py, PyAny>,
    snapshot: &Bound<'py, PyAny>,
    effective: &Bound<'py, PyAny>,
    timing: &Bound<'py, PyAny>,
    feed: &Bound<'py, PyAny>,
    sources: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = plan.py();
    let job = PyDict::new(py);
    let monitored = monitor.is_truthy()?;
    job.set_item("id", id)?;
    job.set_item("plan", plan)?;
    job.set_item(
        "monitor_id",
        if monitored {
            monitor.get_item("id")?
        } else {
            py.None().into_bound(py)
        },
    )?;
    job.set_item("execution_plan", effective)?;
    job.set_item("audit_version", 1)?;
    job.set_item("scope_snapshot", snapshot)?;
    job.set_item("scope_summary", scan_scope_summary(snapshot)?)?;
    job.set_item("fingerprint", fingerprint)?;
    job.set_item("timing_version", timing)?;
    job.set_item("market_feed", feed)?;
    job.set_item("market_sources", sources)?;
    job.set_item("status", "queued")?;
    job.set_item("phase", "queued")?;
    if monitored {
        job.set_item("source", "monitor")?;
    } else {
        job.set_item("source", source)?;
    }
    job.set_item("created", now)?;
    job.set_item("queued_at", now)?;
    job.set_item(
        "monitor_snapshot",
        if monitored {
            monitor.clone()
        } else {
            py.None().into_bound(py)
        },
    )?;
    for key in ["started", "finished"] {
        job.set_item(key, py.None())?;
    }
    for key in ["total", "done"] {
        job.set_item(key, 0)?;
    }
    for key in ["results", "failures"] {
        job.set_item(key, PyList::empty(py))?;
    }
    job.set_item("matched_count", 0)?;
    job.set_item("controls", PyList::empty(py))?;
    job.set_item("updated", now)?;
    if monitored {
        job.set_item("push_audit_version", 1)?;
    }
    if schedule.is_truthy()? {
        let slot = get(schedule, "last_schedule_slot")?;
        if !slot.is_none() {
            job.set_item("trigger_slot", slot)?;
        }
    }
    if parent.is_truthy()? {
        if monitored {
            job.set_item(
                "session_trigger",
                parent.call_method1("get", ("session_trigger", parent.get_item("created")?))?,
            )?;
            if parent.contains("trigger_slot")? {
                job.set_item("trigger_slot", parent.get_item("trigger_slot")?)?;
            }
        }
        job.set_item("retry_of", parent.get_item("id")?)?;
        let frozen = get(parent, "execution_plan")?;
        if frozen.is_truthy()? {
            job.set_item("execution_plan", frozen)?;
        }
        for key in ["scope_snapshot", "scope_summary", "targets"] {
            if parent.contains(key)? {
                job.set_item(key, parent.get_item(key)?)?;
            }
        }
        let done = PySet::empty(py)?;
        for row in list(parent, "results")?.try_iter()? {
            let row = row?;
            if !row.get_item("status")?.eq("failed")? {
                done.add((row.get_item("symbol")?, row.get_item("period")?))?;
            }
        }
        if let Some(targets) = job.get_item("targets")?.filter(|v| !v.is_none()) {
            if targets.is_truthy()? {
                let overrides = dict(parent, "retry_periods")?;
                let remaining = PyDict::new(py);
                let selected = PyList::empty(py);
                for target in targets.try_iter()? {
                    let target = target?;
                    let sym = target.get_item("symbol")?;
                    let periods =
                        overrides.call_method1("get", (&sym, plan.get_item("periods")?))?;
                    let missing = PyList::empty(py);
                    for period in periods.try_iter()? {
                        let period = period?;
                        if !done.contains((&sym, &period))? {
                            missing.append(period)?;
                        }
                    }
                    if !missing.is_empty() {
                        selected.append(target)?;
                    }
                    remaining.set_item(sym, missing)?;
                }
                job.set_item("targets", selected)?;
                job.set_item("retry_periods", remaining)?;
            }
        }
    }
    Ok(job)
}

#[pyfunction]
pub fn scan_job_view<'py>(
    job: &Bound<'py, PyDict>,
    reused: &Bound<'py, PyAny>,
    reason: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = job.py();
    let builtins = py.import("builtins")?;
    let value = job.copy()?;
    let j = job.as_any();
    let state = j.get_item("status")?;
    let is = |states: &[&str]| -> PyResult<bool> {
        for s in states {
            if state.eq(*s)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    value.set_item("job_id", j.get_item("id")?)?;
    value.set_item(
        "complete",
        is(&["completed", "partial", "cancelled", "failed", "interrupted"])?,
    )?;
    value.set_item("ready", is(&["completed", "partial"])?)?;
    let total = j.call_method1("get", ("total", 0))?;
    let done = j.call_method1("get", ("done", 0))?;
    let progress = if total.is_truthy()? {
        let percent = 100i32.into_pyobject(py)?.as_any().mul(done)?.div(total)?;
        builtins.call_method1("round", (percent, 1))?
    } else {
        py.None().into_bound(py)
    };
    value.set_item("progress_percent", progress)?;
    let mut end = get(j, "finished")?;
    if !end.is_truthy()? {
        end = clock.call0()?;
    }
    let start = j.call_method1("get", ("created", clock.call0()?))?;
    let seconds = builtins.call_method1("round", (end.sub(start)?,))?;
    value.set_item(
        "elapsed_seconds",
        builtins.call_method1("max", (0, seconds))?,
    )?;
    if let Some(f) = job.get_item("failures")? {
        value.set_item("failure_count", f.len()?)?;
    } else {
        value.set_item(
            "failure_count",
            j.call_method1("get", ("failure_count", 0))?,
        )?;
    }
    value.set_item("reused", reused)?;
    value.set_item("reuse_reason", reason)?;
    value.set_item(
        "retry_after_seconds",
        is(&["queued", "running", "pausing", "cancelling"])?.then_some(5),
    )?;
    value.set_item("needs_action", is(&["paused", "failed", "interrupted"])?)?;
    value.set_item("queue_position", py.None())?;
    Ok(value)
}

#[pyfunction]
pub fn scan_job_summary_row<'py>(
    job: &Bound<'py, PyDict>,
    clock: &Bound<'py, PyAny>,
    dump: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyTuple>> {
    let summary = scan_job_summary(job)?;
    let job = job.as_any();
    let updated = job.call_method1("get", ("updated", clock.call0()?))?;
    let created = job.call_method1("get", ("created", updated))?;
    let queued = job.call_method1("get", ("queued_at", &created))?;
    PyTuple::new(
        job.py(),
        [
            job.get_item("id")?,
            created,
            queued,
            job.get_item("status")?,
            summary.as_any().get_item("market")?,
            get(&dict(job, "plan")?, "id")?,
            dump.call1((summary,))?,
        ],
    )
}

#[pyfunction]
pub fn scan_hydrate_job<'py>(
    checkpoint: &Bound<'py, PyAny>,
    summary: &Bound<'py, PyAny>,
    pending: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let loads = checkpoint.py().import("json")?.getattr("loads")?;
    let job = loads.call1((checkpoint,))?;
    let progress = PyDict::new(job.py());
    if summary.is_truthy()? {
        let stored = loads.call1((summary,))?;
        for key in nas_market_storage::jobs::PROGRESS_FIELDS {
            if stored.contains(key)? {
                progress.set_item(key, stored.get_item(key)?)?;
            }
        }
    }
    job.call_method1("update", (progress,))?;
    for payload in pending.try_iter()? {
        let result = loads.call1((payload?,))?;
        job.get_item("results")?
            .call_method1("append", (&result,))?;
        if result.get_item("status")?.eq("failed")? {
            job.get_item("failures")?
                .call_method1("append", (result,))?;
        }
    }
    Ok(job)
}

fn receipt_fields<'py>(row: &Bound<'py, PyAny>, fields: &[&str]) -> PyResult<Bound<'py, PyDict>> {
    let record = PyDict::new(row.py());
    for (index, key) in fields.iter().enumerate() {
        record.set_item(*key, row.get_item(index)?)?;
    }
    Ok(record)
}

#[pyfunction]
pub fn scan_push_audit<'py>(
    job: &Bound<'py, PyAny>,
    database: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    use nas_market_storage::jobs::{DELIVERIES_BY_JOB, SIGNALS_BY_JOB};
    let py = job.py();
    let audit = PyDict::new(py);
    let known = get(job, "push_audit_version")?.is_truthy()?;
    audit.set_item("known", known)?;
    if known {
        let signals = crate::python_db::with_connection(database, |db| {
            db.call_method1("execute", ("BEGIN",))?;
            let has_outbox = db
                .call_method1(
                    "execute",
                    ("SELECT 1 FROM sqlite_master WHERE name='notification_outbox'",),
                )?
                .call_method0("fetchone")?
                .is_truthy()?;
            let params = PyTuple::new(py, [job.get_item("id")?])?;
            let records = PyDict::new(py);
            for row in db
                .call_method1("execute", (SIGNALS_BY_JOB, &params))?
                .try_iter()?
            {
                let row = row?;
                let signal = receipt_fields(
                    &row,
                    &[
                        "event_id",
                        "symbol",
                        "period",
                        "confirmation",
                        "detected_at",
                        "reason",
                    ],
                )?;
                signal.set_item("deliveries", PyList::empty(py))?;
                records.set_item(row.get_item(0)?, signal)?;
            }
            if !records.is_empty() && has_outbox {
                for row in db
                    .call_method1("execute", (DELIVERIES_BY_JOB, &params))?
                    .try_iter()?
                {
                    let row = row?;
                    let delivery = receipt_fields(
                        &row,
                        &[
                            "channel_id",
                            "channel",
                            "status",
                            "attempts",
                            "error",
                            "updated",
                        ],
                    )?;
                    records
                        .as_any()
                        .get_item(row.get_item(6)?)?
                        .get_item("deliveries")?
                        .call_method1("append", (delivery,))?;
                }
            }
            Ok(records.values())
        })?;
        audit.set_item("signals", signals)?;
    }
    Ok(audit)
}
