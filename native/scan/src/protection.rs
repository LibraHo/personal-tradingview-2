//! User-requested post-fill protection. A durable child intent precedes a
//! preview. Only a missing operation can submit that intent; ambiguous broker
//! responses pause the plan until an operator reconciles it.
use crate::order_numbers::trade_number;
use crate::order_preview::{denied, get};
use pyo3::{
    exceptions::PyException,
    prelude::*,
    types::{PyDict, PySlice, PyString},
};

fn reject<T>(py: Python<'_>, msg: &str) -> PyResult<T> {
    Err(denied(
        &py.import("app.trading")?.getattr("TradeError")?,
        msg,
    ))
}
fn number_or_zero<'py>(row: &Bound<'py, PyAny>, key: &str) -> PyResult<Bound<'py, PyAny>> {
    let py = row.py();
    let val = get(row, key)?;
    if val.is_truthy()? {
        py.import("builtins")?.call_method1("float", (val,))
    } else {
        Ok(0f64.into_pyobject(py)?.into_any())
    }
}
fn checked_label(value: &Bound<'_, PyAny>) -> PyResult<String> {
    value.hash()?;
    Ok(value.extract().unwrap_or_default())
}
fn accepted(op: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(matches!(
        checked_label(&op.get_item("state")?)?.as_str(),
        "ACCEPTED" | "RECONCILED"
    ))
}

#[pyfunction]
pub fn stop_config<'py>(py: Python<'py>, raw: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
    if !raw.is_instance_of::<PyDict>() {
        return reject(py, "止损方案格式不正确");
    }
    let name = raw
        .call_method1("get", ("name", ""))?
        .str()?
        .call_method0("strip")?;
    let percent = trade_number(py, &get(raw, "percent")?, "止损比例", true)?;
    let tolerance = trade_number(
        py,
        &raw.call_method1("get", ("tolerance", 0))?,
        "美元容限",
        false,
    )?;
    let mode = raw.call_method1("get", ("mode", "STOP"))?;
    if name.len()? == 0
        || name.len()? > 40
        || percent.ge(100)?
        || !matches!(checked_label(&mode)?.as_str(), "STOP" | "STOP_LIMIT")
    {
        return reject(py, "方案名称须为 1–40 字，止损比例须在 0 和 100 之间");
    }
    let decimal = py.import("decimal")?.getattr("Decimal")?;
    if tolerance.lt(0)?
        || tolerance.gt(100)?
        || !tolerance.eq(tolerance.call_method1("quantize", (decimal.call1((".0001",))?,))?)?
    {
        return reject(py, "美元容限须在 0–100 之间，最多四位小数");
    }
    let out = PyDict::new(py);
    out.set_item("name", name)?;
    out.set_item("percent", percent.extract::<f64>()?)?;
    out.set_item("mode", &mode)?;
    if mode.eq("STOP_LIMIT")? {
        out.set_item("tolerance", tolerance.extract::<f64>()?)?;
    } else {
        out.set_item("tolerance", 0)?;
    }
    let fixed = get(raw, "trigger_price")?;
    if !fixed.is_none() {
        let trigger = trade_number(py, &fixed, "固定止损触发价", true)?;
        if !trigger.eq(trigger.call_method1("quantize", (decimal.call1((".01",))?,))?)? {
            return reject(py, "固定止损价格最多两位小数");
        }
        out.set_item("trigger_price", trigger.extract::<f64>()?)?;
    }
    Ok(out)
}

#[pyfunction]
pub fn stop_prices<'py>(
    py: Python<'py>,
    basis: &Bound<'py, PyAny>,
    config: &Bound<'py, PyAny>,
) -> PyResult<(f64, Bound<'py, PyAny>)> {
    let decimal = py.import("decimal")?.getattr("Decimal")?;
    let exact = |v: &Bound<'py, PyAny>| decimal.call1((v.str()?,));
    let fixed = get(config, "trigger_price")?;
    let trigger = if !fixed.is_none() {
        exact(&fixed)?
    } else {
        let basis = exact(basis)?;
        let loss = exact(&config.get_item("percent")?)?.div(100)?;
        basis.mul(1i32.into_pyobject(py)?.as_any().sub(loss)?)?
    };
    let round = |v: &Bound<'py, PyAny>| -> PyResult<f64> {
        let step = if get(config, "option")?.is_truthy()? || v.ge(1)? {
            ".01"
        } else {
            ".0001"
        };
        let kw = PyDict::new(py);
        kw.set_item("rounding", "ROUND_DOWN")?;
        v.call_method("quantize", (decimal.call1((step,))?,), Some(&kw))?
            .extract()
    };
    let trigger = round(&trigger)?;
    let limited = config.get_item("mode")?.eq("STOP_LIMIT")?;
    let limit = if limited {
        let base = exact(&trigger.into_pyobject(py)?.into_any())?;
        let delta = exact(&config.get_item("tolerance")?)?;
        round(&base.sub(delta)?)?.into_pyobject(py)?.into_any()
    } else {
        0i32.into_pyobject(py)?.into_any()
    };
    if trigger <= 0. || (limited && limit.le(0)?) {
        return reject(py, "止损比例或容限导致价格不大于零");
    }
    Ok((trigger, limit))
}

#[pyfunction]
pub fn verify_child_stop(child: &Bound<'_, PyAny>, expected: &Bound<'_, PyAny>) -> PyResult<()> {
    if !number_or_zero(child, "qty")?.eq(expected.get_item("qty")?)?
        || !get(child, "trd_side")?.eq("SELL")?
        || !get(child, "code")?.eq(expected.get_item("code")?)?
        || !get(child, "order_type")?.eq(expected.get_item("order_type")?)?
    {
        return reject(child.py(), "止损订单内容已变化，请人工核对保护数量");
    }
    if !number_or_zero(child, "aux_price")?.eq(expected.get_item("aux_price")?)?
        || (expected.get_item("order_type")?.eq("STOP_LIMIT")?
            && !number_or_zero(child, "price")?.eq(expected.get_item("price")?)?)
    {
        return reject(child.py(), "止损价格已变化，请人工核对");
    }
    Ok(())
}

fn remark<'py>(id: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    PyString::new(id.py(), "NMT:").as_any().add(id)
}
fn submit<'py>(
    engine: &Bound<'py, PyAny>,
    owner: &Bound<'py, PyAny>,
    order: &Bound<'py, PyAny>,
    id: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let preview = engine.call_method1("preview", (owner, order))?;
    engine.call_method1("commit", (owner, preview.get_item("preview_id")?, id))
}
fn confirm_op(op: &Bound<'_, PyAny>) -> PyResult<()> {
    if !accepted(op)? {
        return reject(op.py(), "止损提交结果未确认，请核对流水；不会自动重发");
    }
    Ok(())
}

// Return false while an accepted intent is waiting to appear in broker orders.
fn reconcile_pending<'py>(
    engine: &Bound<'py, PyAny>,
    plan: &Bound<'py, PyAny>,
    pending: &Bound<'py, PyAny>,
    orders: &Bound<'py, PyDict>,
) -> PyResult<bool> {
    let id = pending.get_item("id")?;
    let mut op = engine.call_method1("operation", (&id,))?;
    if op.is_none() {
        op = submit(
            engine,
            &plan.get_item("owner")?,
            &pending.get_item("order")?,
            &id,
        )?;
    }
    let child = orders.get_item(remark(&id)?)?;
    confirm_op(&op)?;
    let status = match &child {
        Some(row) => checked_label(&get(row, "order_status")?)?,
        None => String::new(),
    };
    if child.as_ref().is_none_or(|c| c.is_none())
        || matches!(
            status.as_str(),
            "UNSUBMITTED" | "WAITING_SUBMIT" | "SUBMITTING"
        )
    {
        plan.set_item("message", "止损请求已受理，等待券商订单确认")?;
        engine.call_method1("save_protection", (plan,))?;
        return Ok(false);
    }
    if !matches!(status.as_str(), "SUBMITTED" | "FILLED_PART" | "FILLED_ALL") {
        return reject(engine.py(), "止损未处于有效状态，请在券商端核对处理");
    }
    verify_child_stop(&child.unwrap(), &pending.get_item("order")?)?;
    for (covered, value) in [("covered", "qty"), ("covered_value", "value")] {
        plan.set_item(
            covered,
            plan.get_item(covered)?.add(pending.get_item(value)?)?,
        )?;
    }
    plan.get_item("children")?.call_method1("append", (id,))?;
    plan.set_item("pending", engine.py().None())?;
    engine.call_method1("save_protection", (plan,))?;
    Ok(true)
}

fn advance<'py>(
    engine: &Bound<'py, PyAny>,
    plan: &Bound<'py, PyAny>,
    active: &Bound<'py, PyAny>,
    new_id: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let py = engine.py();
    let owner = plan.get_item("owner")?;
    let acc = plan.get_item("acc_id")?;
    let env = plan.get_item("env")?;
    engine.call_method1("authorize", (&owner, &acc, &env))?;
    let id = plan.get_item("id")?;
    let op = engine.call_method1("operation", (&id,))?;
    if !accepted(&op)? {
        return reject(py, "买单结果未确认，请先核对操作流水");
    }
    let rows = engine
        .getattr("broker")?
        .call_method1("orders", (&acc, &env))?;
    let orders = PyDict::new(py);
    for row in rows.try_iter()? {
        let row = row?;
        orders.set_item(get(&row, "remark")?, row)?;
    }
    let Some(parent) = orders.get_item(remark(&id)?)? else {
        return reject(py, "未查到买单，请在券商端核对");
    };
    if !parent.is_truthy()? {
        return reject(py, "未查到买单，请在券商端核对");
    }
    engine.call_method1("verify_prior_stops", (plan.get_item("children")?, &orders))?;
    let pending = plan.get_item("pending")?;
    if pending.is_truthy()? && !reconcile_pending(engine, plan, &pending, &orders)? {
        return Ok(());
    }
    let filled = number_or_zero(&parent, "dealt_qty")?;
    let covered = plan.get_item("covered")?;
    if filled.lt(&covered)? {
        return reject(py, "成交数量出现校正或碎股，请人工核对保护数量");
    }
    let whole = filled.call_method0("__int__")?;
    if !filled.eq(&whole)? {
        return reject(py, "成交数量出现校正或碎股，请人工核对保护数量");
    }
    let delta = whole.sub(&covered)?;
    if delta.is_truthy()? {
        let value = filled
            .mul(number_or_zero(&parent, "dealt_avg_price")?)?
            .sub(plan.get_item("covered_value")?)?;
        if value.le(0)? {
            return reject(py, "无法确定新增成交均价，请人工核对");
        }
        let config = plan.get_item("config")?;
        let (trigger, limit) = stop_prices(py, &value.div(&delta)?, &config)?;
        let order = PyDict::new(py);
        order.set_item("acc_id", acc)?;
        order.set_item("env", env)?;
        order.set_item("code", plan.get_item("code")?)?;
        order.set_item("side", "SELL")?;
        order.set_item("order_type", config.get_item("mode")?)?;
        order.set_item("qty", &delta)?;
        order.set_item("aux_price", trigger)?;
        order.set_item("price", limit)?;
        order.set_item("session", "RTH")?;
        order.set_item(
            "time_in_force",
            if get(&config, "option")?.is_truthy()? {
                "DAY"
            } else {
                "GTC"
            },
        )?;
        let pending = PyDict::new(py);
        pending.set_item("id", new_id.call0()?.str()?)?;
        pending.set_item("qty", &delta)?;
        pending.set_item("value", value)?;
        pending.set_item("order", &order)?;
        plan.set_item("pending", pending)?;
        plan.set_item(
            "message",
            format!(
                "已成交 {} 股，正在提交新增 {} 股的止损",
                whole.str()?,
                delta.str()?
            ),
        )?;
        engine.call_method1("save_protection", (plan,))?;
        let op = submit(
            engine,
            &owner,
            &order,
            &plan.get_item("pending")?.get_item("id")?,
        )?;
        return confirm_op(&op);
    }
    let status = get(&parent, "order_status")?;
    if matches!(
        checked_label(&status)?.as_str(),
        "FILLED_ALL" | "CANCELLED_ALL" | "CANCELLED_PART" | "FAILED" | "DELETED"
    ) {
        plan.set_item("state", "COMPLETE")?;
        plan.set_item(
            "message",
            format!(
                "买单已结束，累计确认止损委托 {} 股；当前有效性请查看券商订单",
                covered.str()?
            ),
        )?;
    } else if active.contains(&status)? {
        plan.set_item(
            "message",
            format!("等待后续成交；累计确认止损委托 {} 股", covered.str()?),
        )?;
    } else {
        return reject(py, "买单状态无法识别，请人工核对");
    }
    engine.call_method1("save_protection", (plan,))?;
    Ok(())
}

#[pyfunction]
pub fn protection_tick(
    engine: &Bound<'_, PyAny>,
    active: &Bound<'_, PyAny>,
    new_id: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = engine.py();
    let error = py.import("app.trading")?.getattr("TradeError")?;
    for plan in engine.call_method0("protections")?.try_iter()? {
        let plan = plan?;
        if !plan.get_item("state")?.eq("WAITING")? {
            continue;
        }
        if let Err(e) = advance(engine, &plan, active, new_id) {
            if !e.is_instance_of::<PyException>(py) {
                return Err(e);
            }
            let msg = if e.matches(py, &error)? {
                e.value(py).str()?.get_item(PySlice::new(py, 0, 300, 1))?
            } else {
                PyString::new(py, "连接异常，跟进已暂停，请核对买单与止损").into_any()
            };
            plan.set_item("state", "PAUSED")?;
            plan.set_item("message", msg)?;
            engine.call_method1("save_protection", (plan,))?;
        }
    }
    Ok(())
}

#[pyfunction]
pub fn protection_record<'py>(
    py: Python<'py>,
    id: &Bound<'py, PyAny>,
    owner: &Bound<'py, PyAny>,
    order: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    if !order.contains("protection")? {
        return Ok(None);
    }
    let plan = PyDict::new(py);
    plan.set_item("id", id)?;
    plan.set_item("owner", owner)?;
    for name in ["acc_id", "env", "code"] {
        plan.set_item(name, order.get_item(name)?)?;
    }
    plan.set_item("config", order.get_item("protection")?)?;
    plan.set_item("state", "WAITING")?;
    plan.set_item("covered", 0)?;
    plan.set_item("covered_value", 0)?;
    plan.set_item("pending", py.None())?;
    plan.set_item("children", pyo3::types::PyList::empty(py))?;
    plan.set_item("message", "等待买入成交；尚未建立止损")?;
    plan.set_item("created", py.import("time")?.call_method0("time")?)?;
    Ok(Some(plan))
}

#[pyfunction]
pub fn pause_protections(engine: &Bound<'_, PyAny>, message: &Bound<'_, PyAny>) -> PyResult<()> {
    for plan in engine.call_method0("protections")?.try_iter()? {
        let plan = plan?;
        if plan.get_item("state")?.eq("WAITING")? {
            plan.set_item("state", "PAUSED")?;
            plan.set_item("message", message)?;
            engine.call_method1("save_protection", (plan,))?;
        }
    }
    Ok(())
}

#[pyfunction]
pub fn resume_protection<'py>(
    engine: &Bound<'py, PyAny>,
    owner: &Bound<'py, PyAny>,
    plan_id: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    for plan in engine.call_method0("protections")?.try_iter()? {
        let plan = plan?;
        if !plan.get_item("id")?.eq(plan_id)? {
            continue;
        }
        if !plan.is_truthy()? || !plan.get_item("state")?.eq("PAUSED")? {
            break;
        }
        engine.call_method1(
            "authorize",
            (owner, plan.get_item("acc_id")?, plan.get_item("env")?),
        )?;
        plan.set_item("owner", owner)?;
        plan.set_item("state", "WAITING")?;
        plan.set_item("message", "已恢复，正在核对券商成交与止损记录")?;
        engine.call_method1("save_protection", (plan,))?;
        let result = PyDict::new(engine.py());
        result.set_item("ok", true)?;
        return Ok(result);
    }
    reject(engine.py(), "方案不存在或不需要恢复")
}

#[pyfunction]
pub fn verify_prior_stops(
    children: &Bound<'_, PyAny>,
    orders: &Bound<'_, PyAny>,
    db: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = db.py();
    for id in children.try_iter()? {
        let id = id?;
        let child = orders.call_method1("get", (remark(&id)?,))?;
        if !child.is_truthy()?
            || !matches!(
                checked_label(&get(&child, "order_status")?)?.as_str(),
                "SUBMITTED" | "FILLED_PART" | "FILLED_ALL"
            )
        {
            return reject(py, "先前止损已失效或无法确认，后续跟进暂停；请人工核对");
        }
        let row = db
            .call_method1(
                "execute",
                ("SELECT payload FROM operations WHERE id=?", (id,)),
            )?
            .call_method0("fetchone")?;
        if !row.is_truthy()? {
            return reject(py, "缺少先前止损的操作流水，请人工核对保护数量");
        }
        let expected = py
            .import("json")?
            .call_method1("loads", (row.get_item("payload")?,))?;
        verify_child_stop(&child, &expected)?;
    }
    Ok(())
}
