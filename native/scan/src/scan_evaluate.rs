//! Run a complete multi-period scan decision without looking ahead at unclosed bars.
use crate::{order_preview::get, rule_timeline::RuleTimeline, scan_decisions::ScanRules};
use pyo3::{
    basic::CompareOp::*,
    exceptions::{PyKeyError, PyValueError},
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PySlice},
    IntoPyObjectExt,
};

pub(super) fn ordinary_clock(v: &Bound<'_, PyAny>, with_float: bool) -> Option<f64> {
    if !(v.is_exact_instance_of::<PyInt>() || with_float && v.is_exact_instance_of::<PyFloat>()) {
        return None;
    }
    v.extract::<f64>()
        .ok()
        .filter(|n| n.abs() < 9007199254740992.)
}

pub(super) fn aligned(
    rows: &Bound<'_, PyAny>,
    ends: &Bound<'_, PyAny>,
    starts: &Bound<'_, PyAny>,
    cutoff: &Bound<'_, PyAny>,
    preview: bool,
) -> PyResult<Option<usize>> {
    // Python's bisect uses the cutoff's strict less-than comparison, even for
    // Decimal and timestamps outside the exact binary64 integer range.
    let bisect = rows.py().import("bisect")?.getattr("bisect_right")?;
    let mut i = bisect.call1((ends, cutoff))?.extract::<usize>()?;
    while i > 0 && !rows.get_item(i - 1)?.get_item("confirmed")?.is_truthy()? {
        i -= 1
    }
    if preview {
        let k = bisect.call1((starts, cutoff))?.extract::<usize>()?;
        if k > 0 && !rows.get_item(k - 1)?.get_item("confirmed")?.is_truthy()? {
            return Ok(Some(k - 1));
        }
    }
    Ok(i.checked_sub(1))
}

#[pyfunction]
pub fn scan_compare_point<'py>(
    left: &Bound<'py, PyAny>,
    right: &Bound<'py, PyAny>,
    op: &str,
    j: isize,
) -> PyResult<Bound<'py, PyAny>> {
    let py = left.py();
    if j < 0 {
        return Ok(py.None().into_bound(py));
    }
    let x = left.get_item(j)?;
    let y = right.get_item(j)?;
    if x.is_none() || y.is_none() {
        return Ok(py.None().into_bound(py));
    }
    let (prior, current) = match op {
        "gt" => (None, Gt),
        "gte" => (None, Ge),
        "lt" => (None, Lt),
        "lte" => (None, Le),
        "eq" => (None, Eq),
        "cross_above" => (Some(Le), Gt),
        "cross_below" => (Some(Ge), Lt),
        "reach" => (Some(Lt), Ge),
        "fall" => (Some(Gt), Le),
        "enter_eq" => (Some(Ne), Eq),
        "rise_eq" => (Some(Lt), Eq),
        "fall_eq" => (Some(Gt), Eq),
        _ => return Err(PyKeyError::new_err(op.to_owned())),
    };
    if let Some(cmp) = prior {
        if j == 0 {
            return Ok(py.None().into_bound(py));
        }
        let a = left.get_item(j - 1)?;
        if a.is_none() {
            return Ok(py.None().into_bound(py));
        }
        let b = right.get_item(j - 1)?;
        if b.is_none() {
            return Ok(py.None().into_bound(py));
        }
        let condition = a.rich_compare(&b, cmp)?;
        if !condition.is_truthy()? {
            return Ok(condition);
        }
    }
    x.rich_compare(&y, current)
}

/// Keep custom numeric classes and integers beyond the exact range of f64
/// on the scalar path. Non-list sequences are valid scalar operands too.
#[pyfunction]
pub fn scan_compare_series<'py>(
    left: &Bound<'py, PyAny>,
    right: &Bound<'py, PyAny>,
    op: &str,
    vector: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    if !vector.is_none()
        && left.is_exact_instance_of::<PyList>()
        && right.is_exact_instance_of::<PyList>()
    {
        let states = vector.call1((left, right, op))?;
        if !states.is_none() {
            return Ok(states);
        }
    }
    Ok(scan_compare_exact(left, right, op)?.into_any())
}

#[pyfunction]
pub fn scan_compare_exact<'py>(
    left: &Bound<'py, PyAny>,
    right: &Bound<'py, PyAny>,
    op: &str,
) -> PyResult<Bound<'py, PyList>> {
    let states = PyList::empty(left.py());
    for i in 0..left.len()? {
        states.append(scan_compare_point(left, right, op, i as isize)?)?;
    }
    Ok(states)
}

fn prepare<'py>(
    bindings: &Bound<'py, PyAny>,
    compiled: &Bound<'py, PyAny>,
    rule: &Bound<'py, PyAny>,
    data: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    first_decision: usize,
    us: bool,
) -> PyResult<bool> {
    let py = rule.py();
    let chosen = get(rule, "period")?;
    let rp = if chosen.is_truthy()? {
        chosen
    } else {
        period.clone()
    };
    let rows = data.get_item(&rp)?;
    let cross = rp.ne(period)?;
    // For a simple current-bar alert, only evaluate requested prefixes. Never
    // truncate the underlying history, or skip a cross-period or streak input.
    let side = |key: &str| {
        let operand=rule.get_item(key)?;
        let start=if !cross && first_decision>0 && operand.get_item("name")?.eq("CHANLUN")?
            && rule.get_item("op")?.eq("gte")?
            && rule.call_method1("get",("temporal","current"))?.eq("current")?
            && rule.call_method1("get",("offset",0))?.eq(0)?
            && operand.call_method1("get",("offset",0))?.eq(0)? {
            first_decision
        } else { 0 };
        crate::scan_operand::series_from(py,&rows,&operand,bindings,start,&rp.extract::<String>()?,us)
    };
    let left = side("left")?;
    let right = side("right")?;
    let ends = PyList::empty(py);
    let starts = PyList::empty(py);
    // One clock per source row; same-period rules only require validation.
    // Preserve V1's order of missing-field errors, including the eagerly read time default.
    let close = pyo3::intern!(py, "close_time");
    let time = pyo3::intern!(py, "time");
    let open = pyo3::intern!(py, "open_time");
    for row in rows.try_iter()? {
        let stamp = row?.get_item(close)?;
        if cross {
            ends.append(stamp)?;
        }
    }
    for row in rows.try_iter()? {
        let row = row?;
        let timestamp = row.get_item(time)?;
        if let Ok(dict) = row.downcast_exact::<PyDict>() {
            if cross {
                starts.append(dict.get_item(open)?.unwrap_or(timestamp))?;
            }
        } else {
            let start = row.call_method1("get", (open, timestamp))?;
            if cross {
                starts.append(start)?;
            }
        }
    }
    let states =
        bindings
            .getattr("compare_series")?
            .call1((&left, &right, rule.get_item("op")?))?;
    let mut end_clock = Vec::new();
    let mut start_clock = Vec::new();
    let mut confirmed = Vec::new();
    let mut fast = false;
    if cross {
        if let (Some(e), Some(s)) = (
            ends.iter().map(|v| ordinary_clock(&v, false)).collect(),
            starts.iter().map(|v| ordinary_clock(&v, false)).collect(),
        ) {
            fast = true;
            for row in rows.try_iter()? {
                if !row?.contains("confirmed")? {
                    fast = false;
                    break;
                }
            }
            if fast {
                for row in rows.try_iter()? {
                    confirmed.push(row?.get_item("confirmed")?.is_truthy()?);
                }
                end_clock = e;
                start_clock = s;
            }
        }
    }
    let temporal = rule.call_method1("get", ("temporal", "current"))?;
    let option =
        |k: &str, default: usize| rule.call_method1("get", (k, default))?.extract::<usize>();
    let timeline = RuleTimeline::new(
        end_clock,
        start_clock,
        confirmed,
        states.extract()?,
        &temporal.extract::<String>()?,
        option("offset", 0)?,
        option("window", 1)?,
        option("min_count", 1)?,
        get(rule, "max_count")?.extract()?,
    )?;
    let needed = crate::scan_plan::scan_rule_history(rule, bindings)?;
    let clocks = cross.then_some((ends, starts, fast));
    compiled.call_method1(
        "add",
        (
            rule,
            needed,
            rp,
            cross,
            rows,
            left,
            right,
            Py::new(py, timeline)?,
            clocks,
        ),
    )?;
    Ok(cross)
}

fn missing(plan: &Bound<'_, PyAny>, checks: &Bound<'_, PyAny>) -> PyResult<PyErr> {
    let mut missing = Vec::new();
    for (i, check) in checks.try_iter()?.enumerate() {
        let check = check?;
        if check.get_item("valid")?.is_truthy()? {
            continue;
        }
        let rule = plan.get_item("rules")?.get_item(i)?;
        let mut operands = Vec::new();
        for side in ["left", "right"] {
            let value = rule.get_item(side)?;
            let name = value.get_item("name")?;
            if !name.eq("NUMBER")? {
                operands.push(
                    name.add(".")?
                        .add(value.call_method1("get", ("line", ""))?)?
                        .extract::<String>()?,
                );
            }
        }
        let label = get(&rule, "name")?;
        let label = if label.is_truthy()? {
            label
        } else {
            format!("条件 {}", i + 1).into_bound_py_any(plan.py())?
        };
        missing.push(
            label
                .add("（")?
                .add(operands.join(" / "))?
                .add(" · ")?
                .add(check.get_item("period")?)?
                .add("）")?
                .extract::<String>()?,
        );
    }
    Ok(PyValueError::new_err(if missing.is_empty() {
        "指标预热数据不足或数据缺失".into()
    } else {
        format!("指标预热数据不足或数据缺失：{}", missing.join("；"))
    }))
}

#[pyfunction]
#[pyo3(signature=(bindings,data,plan,period,history_limit,strict,since))]
pub fn scan_evaluate<'py>(
    py: Python<'py>,
    bindings: &Bound<'py, PyAny>,
    data: &Bound<'py, PyAny>,
    plan: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    history_limit: &Bound<'py, PyAny>,
    strict: bool,
    since: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    bindings.getattr("validate_plan")?.call1((plan,))?;
    // Locked events are only observable on a completed candle. In a combined
    // plan align every operand to that same close, including cross-period rows.
    let mut live = plan.call_method1("get", ("live", true))?.is_truthy()?;
    let mut us = false;
    for rule in plan.get_item("rules")?.try_iter()? {
        let rule = rule?;
        for key in ["left","right"] {
            let side = rule.get_item(key)?;
            if side.get_item("name")?.eq("CHANLUN")? {
                us = match plan.call_method1("get", ("_chan_us",))?.extract::<Option<bool>>()? {
                    Some(v) => v,
                    None => plan.call_method1("get", ("scope", PyDict::new(py)))?
                        .call_method1("get", ("market",))?.eq("US")?,
                };
                if side.get_item("line")?.extract::<String>()?.ends_with("_LOCKED") {
                    live = false;
                }
            }
        }
    }
    let base = data.get_item(period)?;
    let decisions = PyList::empty(py);
    for (i, row) in base.try_iter()?.enumerate() {
        let row = row?;
        if live || row.get_item("confirmed")?.is_truthy()? {
            decisions.append(i)?;
        }
    }
    let lookback = plan
        .call_method1("get", ("lookback", 1))?
        .extract::<usize>()?;
    let shortage = bindings.getattr("HistoryShortage")?;
    if strict && decisions.len() < lookback {
        return Err(PyErr::from_value(shortage.call1((
            period,
            lookback,
            decisions.len(),
        ))?));
    }
    if decisions.is_empty() {
        return Err(PyValueError::new_err("无已完成 K 线"));
    }
    let first = decisions
        .get_item(decisions.len() - decisions.len().min(lookback))?
        .extract::<usize>()?;
    let factory = bindings.getattr("_native_scan_rules")?;
    let factory = if factory.is_none() {
        py.get_type::<ScanRules>().into_any()
    } else {
        factory
    };
    let compiled = factory.call1((
        plan.call_method1("get", ("join", "all"))?.eq("all")?,
        shortage,
    ))?;
    let limit = if history_limit.is_truthy()? {
        history_limit.clone()
    } else {
        lookback.into_bound_py_any(py)?
    };
    let slice = py
        .get_type::<PySlice>()
        .call1((limit.call_method0("__neg__")?, py.None()))?;
    let selected = decisions.as_any().get_item(slice)?;
    let start=if selected.len()?>0 {selected.get_item(0)?.extract()?} else {0};
    let mut cross = false;
    for rule in plan.get_item("rules")?.try_iter()? {
        cross |= prepare(bindings, &compiled, &rule?, data, period,start,us)?;
    }
    let results = PyList::empty(py);
    for i in selected.try_iter()? {
        let idx = i?.extract::<usize>()?;
        let row = base.get_item(idx)?;
        let decision = row.get_item("close_time")?;
        let preview = live && !row.get_item("confirmed")?.is_truthy()?;
        let cutoff = if preview {
            let now = bindings.getattr("time")?.call_method0("time")?;
            if now.lt(&decision)? {
                now
            } else {
                decision.clone()
            }
        } else {
            decision.clone()
        };
        let required =
            strict && (idx >= first || (!since.is_none() && row.get_item("time")?.ge(since)?));
        let check = compiled.call_method1(
            "check",
            (
                idx,
                if cross {
                    cutoff
                } else {
                    0.into_bound_py_any(py)?
                },
                preview,
                required,
            ),
        )?;
        let out = PyDict::new(py);
        out.set_item("match", check.get_item(0)?)?;
        out.set_item("valid", check.get_item(1)?)?;
        out.set_item("time", row.get_item("time")?)?;
        out.set_item("close_time", decision)?;
        out.set_item("checks", check.get_item(2)?)?;
        out.set_item("confirmed", row.get_item("confirmed")?)?;
        results.append(out)?;
    }
    if !results.is_empty() {
        let row = results.get_item(results.len() - 1)?;
        if !row.get_item("valid")?.is_truthy()? {
            return Err(missing(plan, &row.get_item("checks")?)?);
        }
    } else {
        return Err(PyValueError::new_err("指标预热数据不足或数据缺失"));
    }
    Ok(results)
}
