//! The preview path cannot submit a broker mutation. All broker reads use the
//! gateway's configured adapter and its existing account/grant checks.
use pyo3::{prelude::*, types::PyDict};

pub(super) fn denied(error: &Bound<'_, PyAny>, msg: &str) -> PyErr {
    match error.call1((msg,)) {
        Ok(value) => PyErr::from_value(value),
        Err(e) => e,
    }
}
pub(super) fn get<'py>(record: &Bound<'py, PyAny>, key: &str) -> PyResult<Bound<'py, PyAny>> {
    record.call_method1("get", (key,))
}

#[pyfunction]
pub fn trade_preview<'py>(
    py: Python<'py>,
    engine: &Bound<'py, PyAny>,
    owner: &Bound<'py, PyAny>,
    data: &Bound<'py, PyDict>,
    token: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    error: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let action = data.call_method1("get", ("action", "PLACE"))?;
    action.hash()?;
    let kind = action.extract::<String>().unwrap_or_default();
    if !matches!(kind.as_str(), "PLACE" | "CANCEL" | "MODIFY") {
        return Err(denied(error, "不支持的操作"));
    }
    let account = data.call_method1("get", ("acc_id", ""))?.str()?;
    let env = get(data, "env")?;
    engine.call_method1("authorize", (owner, &account, &env))?;
    let mut original = py.None().into_bound(py);
    let order = if kind == "PLACE" {
        engine.call_method1("normalize", (data,))?
    } else {
        original = engine.call_method1("find_order", (&account, &env, get(data, "order_id")?))?;
        if kind == "CANCEL" {
            let result = PyDict::new(py);
            result.set_item("acc_id", &account)?;
            result.set_item("env", &env)?;
            result.set_item("order_id", original.get_item("order_id")?.str()?)?;
            for (target, source) in [
                ("code", "code"),
                ("side", "trd_side"),
                ("qty", "qty"),
                ("price", "price"),
                ("order_type", "order_type"),
            ] {
                result.set_item(target, original.get_item(source)?)?;
            }
            result.into_any()
        } else {
            let order_type = original.get_item("order_type")?;
            order_type.hash()?;
            if !order_type.extract::<String>().is_ok_and(|kind| {
                nas_market_trading::order_types::MODIFIABLE.contains(&kind.as_str())
            }) {
                return Err(denied(
                    error,
                    "第一版只支持限价及固定止损改单；其他类型请撤单后重设",
                ));
            }
            let session = get(&original, "session")?;
            session.hash()?;
            if !matches!(
                session.extract::<String>().as_deref(),
                Ok("RTH" | "ETH" | "OVERNIGHT" | "ALL")
            ) {
                return Err(denied(error, "无法确认原订单交易时段，请在券商客户端修改"));
            }
            let fields = data.copy()?;
            fields.set_item("code", original.get_item("code")?)?;
            fields.set_item("side", original.get_item("trd_side")?)?;
            fields.set_item("order_type", order_type)?;
            fields.set_item("session", session)?;
            fields.set_item(
                "time_in_force",
                original.call_method1("get", ("time_in_force", "DAY"))?,
            )?;
            let result = engine.call_method1("normalize", (fields,))?;
            result.set_item("order_id", original.get_item("order_id")?.str()?)?;
            if result.contains("protection")? {
                return Err(denied(error, "已有订单不能通过改单追加自动止损方案"));
            }
            result
        }
    };
    if kind != "CANCEL" {
        engine.call_method1("check_capacity", (&order, &original))?;
    }
    let id = token.call1((24,))?;
    let saved = PyDict::new(py);
    saved.set_item("owner", owner)?;
    saved.set_item("expires", clock.call0()?.add(20)?)?;
    saved.set_item("action", action)?;
    saved.set_item("order", order)?;
    // Brokers can reuse row dictionaries between reads. Keep the values the user previewed.
    let snapshot = if original.is_none() {
        original
    } else {
        original.call_method0("copy")?
    };
    saved.set_item("original", snapshot)?;
    saved.set_item("preview_id", &id)?;
    engine.getattr("previews")?.set_item(id, &saved)?;
    let result = saved.copy()?;
    result.del_item("owner")?;
    result.del_item("original")?;
    Ok(result)
}

#[pyfunction]
#[pyo3(signature=(broker, order, existing, number, active, error))]
pub fn trade_capacity<'py>(
    broker: &Bound<'py, PyAny>,
    order: &Bound<'py, PyDict>,
    existing: Option<&Bound<'py, PyAny>>,
    number: &Bound<'py, PyAny>,
    active: &Bound<'py, PyAny>,
    error: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let py = broker.py();
    let account = order.as_any().get_item("acc_id")?;
    let env = order.as_any().get_item("env")?;
    let existing = match existing {
        Some(v) if v.is_truthy()? => Some(v),
        _ => None,
    };
    let id = existing.map(|v| v.get_item("order_id")).transpose()?;
    let limit = broker.call_method1("capacity", (order, id))?;
    let number_field = |r: &Bound<'py, PyAny>, field: &str, label: &str, positive: bool| {
        number.call1((get(r, field)?, label, positive))
    };
    let qty = order.as_any().get_item("qty")?;
    let remaining = match existing {
        Some(old) => {
            qty.sub(number_field(old, "dealt_qty", "券商已成交数量", false)?.extract::<f64>()?)?
        }
        None => qty.sub(0)?,
    };
    if remaining.le(0)? {
        return Err(denied(error, "订单数量须大于已成交数量"));
    }
    let requested = if existing.is_some() { &qty } else { &remaining };
    if order.as_any().get_item("side")?.eq("BUY")? {
        if requested.gt(number_field(
            &limit,
            "max_cash_buy",
            "券商现金购买能力",
            false,
        )?)? {
            return Err(denied(error, "现金购买能力不足；第一版不启用融资买入"));
        }
        return Ok(());
    }
    let code = order.as_any().get_item("code")?;
    let mut holding = None;
    for pos in broker
        .call_method1("positions", (&account, &env))?
        .try_iter()?
    {
        let pos = pos?;
        if pos.get_item("code")?.eq(&code)? {
            holding = Some(pos);
            break;
        }
    }
    let no_long = || denied(error, "没有可卖出的多头持仓；第一版不允许做空");
    let pos = holding.ok_or_else(no_long)?;
    if !pos.is_truthy()?
        || number_field(&pos, "qty", "券商持仓数量", false)?.le(0)?
        || get(&pos, "position_side")?.eq("SHORT")?
    {
        return Err(no_long());
    }
    let mut available =
        number_field(&pos, "can_sell_qty", "券商可卖持仓", false)?.extract::<f64>()?;
    if get(order, "close_position")?.is_truthy()? {
        let position_qty = || {
            py.import("builtins")?
                .getattr("float")?
                .call1((pos.get_item("qty")?,))
        };
        if existing.is_some() || !position_qty()?.eq(&qty)? {
            return Err(denied(error, "持仓数量已变化或含碎股，请重新打开平仓面板"));
        }
        if available < position_qty()?.extract::<f64>()? {
            return Err(denied(
                error,
                "已有卖单或止损占用持仓，不能完整平仓；请先在订单中处理并确认撤单完成",
            ));
        }
        let mut pending = false;
        for row in broker
            .call_method1("orders", (&account, &env))?
            .try_iter()?
        {
            let row = row?;
            if get(&row, "code")?.eq(&code)?
                && get(&row, "trd_side")?.eq("BUY")?
                && active.contains(get(&row, "order_status")?)?
            {
                pending = true;
            }
        }
        if pending {
            return Err(denied(
                error,
                "该股仍有未结束的买单，可能继续增加持仓；请先撤销并确认买单结束",
            ));
        }
    }
    if let Some(old) = existing {
        let initial = number_field(old, "qty", "券商订单数量", true)?.extract::<f64>()?;
        let filled = number_field(old, "dealt_qty", "券商已成交数量", false)?.extract::<f64>()?;
        available += (initial - filled).max(0.);
    }
    if remaining.gt(available)?
        || requested.gt(number_field(
            &limit,
            "max_position_sell",
            "券商可卖数量",
            false,
        )?)?
    {
        return Err(denied(
            error,
            "可卖数量不足，已有卖单/止损单可能占用了持仓；请先检查订单",
        ));
    }
    Ok(())
}
