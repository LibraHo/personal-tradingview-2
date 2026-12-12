//! Process a closed strategy candle. The async adapter supplies market data
//! and the account gateway; no broker call can precede the durable candle claim.
use crate::order_preview::get;
use pyo3::{prelude::*, types::PyDict};

#[pyfunction]
pub fn strategy_poll_signal<'py>(
    store: &Bound<'py, PyAny>,
    sessions: &Bound<'py, PyAny>,
    item: &Bound<'py, PyAny>,
    result: &Bound<'py, PyAny>,
    periods: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Option<(&'static str, Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
    let id = item.get_item("id")?;
    let cfg = item.get_item("config")?;
    let current = store.call_method1("get", (&id,))?;
    if !current.get_item("enabled")?.is_truthy()?
        || current
            .get_item("revision")?
            .ne(item.get_item("revision")?)?
    {
        return Ok(None);
    }
    if get(result, "stale")?.is_truthy()? {
        let message = "行情过期，暂停信号执行";
        if current.get_item("status")?.ne(message)? {
            store.call_method1("event", (&id, "STALE", message))?;
        }
        return Ok(None);
    }
    let stamp = result.get_item("bar_time")?;
    let interval = periods.get_item(cfg.get_item("period")?)?.mul(1.5)?;
    let missed = stamp.sub(current.get_item("last_bar")?)?.gt(interval)?
        || clock.call0()?.sub(result.get_item("bar_end")?)?.gt(90)?;
    if !store
        .call_method1(
            "claim",
            (&id, &stamp, missed, current.get_item("revision")?),
        )?
        .is_truthy()?
        || missed
    {
        return Ok(None);
    }
    let buy = result.get_item("buy")?.is_truthy()?;
    let sell = result.get_item("sell")?.is_truthy()?;
    let side = match (buy, sell) {
        (true, true) => {
            store.call_method1(
                "event",
                (&id, "CONFLICT", "买卖条件同时满足，本根不执行", result),
            )?;
            return Ok(None);
        }
        (false, false) => {
            store.call_method1("event", (&id, "CHECK", "已检查收线 · 条件未满足", result))?;
            return Ok(None);
        }
        (true, false) => "BUY",
        (false, true) => "SELL",
    };
    store.call_method1(
        "event",
        (
            &id,
            "SIGNAL",
            if buy {
                "买入条件满足"
            } else {
                "卖出条件满足"
            },
            result,
        ),
    )?;
    let arm = store.getattr("arms")?.call_method1("get", (&id,))?;
    if !arm.is_truthy()? {
        return Ok(None);
    }
    if !sessions
        .call_method1("valid", (arm.get_item("owner")?, clock.call0()?))?
        .is_truthy()?
        || arm.get_item("expires")?.le(clock.call0()?)?
        || arm
            .get_item("executions")?
            .ge(cfg.get_item("execution")?.get_item("max_executions")?)?
    {
        store.call_method1("disarm", (&id,))?;
        return Ok(None);
    }
    Ok(Some((side, arm, stamp)))
}

#[pyfunction]
pub fn strategy_poll_receipt(
    py: Python<'_>,
    store: &Bound<'_, PyAny>,
    id: &Bound<'_, PyAny>,
    config: &Bound<'_, PyAny>,
    arm: &Bound<'_, PyAny>,
    stamp: &Bound<'_, PyAny>,
    operation: &Bound<'_, PyAny>,
) -> PyResult<()> {
    arm.set_item("executions", arm.get_item("executions")?.add(1)?)?;
    let state = operation.get_item("state")?;
    let message = match state.extract::<String>()?.as_str() {
        "ACCEPTED" => "接口已受理".into(),
        "REJECTED" => "已拒绝".into(),
        "UNKNOWN" => "结果待核对".into(),
        "SENDING" => "发送中".into(),
        other => other.to_owned(),
    };
    let detail = PyDict::new(py);
    detail.set_item("operation_id", operation.get_item("id")?)?;
    detail.set_item("state", &state)?;
    detail.set_item("bar_time", stamp)?;
    store.call_method1("event", (id, "ORDER", format!("订单{message}"), detail))?;
    if state.ne("ACCEPTED")?
        || arm
            .get_item("executions")?
            .ge(config.get_item("execution")?.get_item("max_executions")?)?
    {
        store.call_method1("revoke", (id,))?;
    }
    Ok(())
}

/// A failed evaluation or a rejected authorization invalidates the current
/// grant. Do not duplicate an unchanged failure on every scheduler tick.
#[pyfunction]
pub fn strategy_poll_failure(
    store: &Bound<'_, PyAny>,
    id: &Bound<'_, PyAny>,
    error: &Bound<'_, PyAny>,
    http_error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    use pyo3::exceptions::{PyException, PyValueError};
    let py = store.py();
    let message = if error.is_instance(http_error)? {
        error.getattr("detail")?.str()?
    } else if error.is_instance_of::<PyValueError>() {
        error.str()?
    } else {
        store.call_method1("revoke", (id,))?;
        if let Err(e) = store.call_method1(
            "event",
            (id, "ERROR", "策略执行异常，自动执行已关闭；请核对流水"),
        ) {
            if !e.is_instance_of::<PyException>(py) {
                return Err(e);
            }
        }
        return Ok(());
    };
    let report = || -> PyResult<()> {
        store.call_method1("revoke", (id,))?;
        let current = store.call_method1("get", (id,))?;
        if current.get_item("status")?.ne(&message)? {
            store.call_method1("event", (id, "ERROR", message))?;
        }
        Ok(())
    };
    match report() {
        Err(e) if e.is_instance_of::<PyValueError>(py) => Ok(()),
        result => result,
    }
}
