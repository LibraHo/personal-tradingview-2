//! A strategy produces a preview and uses the same idempotent commit as the GUI.
use crate::order_preview::{denied, get};
use nas_market_trading::order::{signal_deviation, strategy_limit};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt},
};

fn quantity<'py>(
    row: Option<&Bound<'py, PyAny>>,
    key: &str,
    py: Python<'py>,
) -> PyResult<Bound<'py, PyAny>> {
    if let Some(row) = row {
        let value = get(row, key)?;
        if value.is_truthy()? {
            return Ok(py.import("builtins")?.call_method1("float", (value,))?);
        }
    }
    Ok(PyFloat::new(py, 0.).into_any())
}

#[pyfunction]
pub fn execute_strategy<'py>(
    engine: &Bound<'py, PyAny>,
    owner: &Bound<'py, PyAny>,
    config: &Bound<'py, PyAny>,
    side: &Bound<'py, PyAny>,
    signal: &Bound<'py, PyAny>,
    arm: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = engine.py();
    let trading = py.import("app.trading")?;
    let error = trading.getattr("TradeError")?;
    let clock = py.import("time")?.getattr("time")?;
    let math = py.import("math")?;
    let acc = arm.get_item("acc_id")?;
    let env = arm.get_item("env")?;
    engine.call_method1("authorize", (owner, &acc, &env))?;
    if arm.get_item("expires")?.le(clock.call0()?)? {
        return Err(denied(&error, "策略交易授权已过期"));
    }
    side.hash()?;
    let buy = side.eq("BUY")?;
    if !buy && !side.eq("SELL")? {
        return Err(denied(&error, "信号方向无效"));
    }
    let basis = if signal
        .call_method1("get", ("adjustment", "none"))?
        .eq("none")?
    {
        signal.get_item("close")?
    } else {
        get(signal, "execution_close")?
    };
    if !(basis.is_instance_of::<PyInt>() || basis.is_instance_of::<PyFloat>())
        || !math.call_method1("isfinite", (&basis,))?.is_truthy()?
        || basis.le(0)?
    {
        return Err(denied(
            &error,
            "缺少信号对应的不复权收盘价，无法校验下单价格",
        ));
    }
    let code = config.get_item("symbol")?;
    let rules = config.get_item("execution")?;
    let broker = engine.getattr("broker")?;
    let active = trading.getattr("ACTIVE")?;
    for order in broker.call_method1("orders", (&acc, &env))?.try_iter()? {
        let order = order?;
        if get(&order, "code")?.eq(&code)? && active.contains(get(&order, "order_status")?)? {
            return Err(denied(
                &error,
                "该股票已有未结束订单，请先核对；策略不自动撤单",
            ));
        }
    }
    let mut position = None;
    for row in broker.call_method1("positions", (&acc, &env))?.try_iter()? {
        let row = row?;
        if row.get_item("code")?.eq(&code)? {
            position = Some(row);
            break;
        }
    }
    let qty = if buy {
        if rules.get_item("flat_only")?.is_truthy()?
            && quantity(position.as_ref(), "qty", py)?.ne(0)?
        {
            return Err(denied(&error, "策略设为空仓才买，当前已有持仓"));
        }
        rules.get_item("qty")?
    } else {
        let available = quantity(position.as_ref(), "can_sell_qty", py)?;
        math.call_method1(
            "floor",
            (available.mul(rules.get_item("sell_percent")?)?.div(100)?,),
        )?
    };
    if qty.lt(1)? {
        return Err(denied(&error, "没有符合条件的可卖整股"));
    }
    engine
        .getattr("quote_cache")?
        .call_method1("pop", (&code, py.None()))?;
    let quote = engine.call_method1("quote", (&code,))?;
    let last = py
        .import("builtins")?
        .call_method1("float", (quote.get_item("last_price")?,))?;
    if rules.get_item("session")?.ne("RTH")? || get(&quote, "market_state")?.ne("AFTERNOON")? {
        return Err(denied(
            &error,
            "首版自动策略只在美股常规交易时段提交；其他时段可监控信号",
        ));
    }
    let age: f64 = trading
        .call_method1("quote_age_seconds", (get(&quote, "update_time")?,))?
        .extract()?;
    if age < -2. || age > 15. {
        return Err(denied(&error, "自动策略需要 15 秒内行情快照，已跳过下单"));
    }
    let exceeds = |price: &Bound<'py, PyAny>| -> PyResult<bool> {
        let tolerance = rules.get_item("max_deviation")?;
        if basis.is_exact_instance_of::<PyInt>() || basis.is_exact_instance_of::<PyFloat>() {
            return signal_deviation(price.extract()?, basis.extract()?)
                .into_pyobject(py)?
                .gt(tolerance);
        }
        price.div(&basis)?.sub(1)?.abs()?.mul(100)?.gt(tolerance)
    };
    if exceeds(&last)? {
        return Err(denied(&error, "现价偏离信号收盘价，跳过追价"));
    }
    let offset = rules.get_item("offset_percent")?;
    let native_price =
        if offset.is_exact_instance_of::<PyInt>() || offset.is_exact_instance_of::<PyFloat>() {
            strategy_limit(last.extract()?, offset.extract()?, buy)
        } else {
            None
        };
    let limit = if let Some(price) = native_price {
        PyFloat::new(py, price).into_any()
    } else {
        // Preserve decimal adapters, arbitrarily large integers and non-finite rounding errors.
        let signed = offset.div(100)?.mul(if buy { 1 } else { -1 })?;
        let raw = last.mul(1_i32.into_pyobject(py)?.add(signed)?)?;
        let step = if raw.ge(1)? { 100 } else { 10000 };
        let ticks = raw.mul(step)?;
        let rounded = if buy {
            math.call_method1("ceil", (ticks.sub(1e-8)?,))?
        } else {
            math.call_method1("floor", (ticks.add(1e-8)?,))?
        };
        rounded.div(step)?
    };
    if exceeds(&limit)? {
        return Err(denied(&error, "限价超出信号价格偏离上限"));
    }
    let payload = PyDict::new(py);
    payload.set_item("action", "PLACE")?;
    payload.set_item("acc_id", acc)?;
    payload.set_item("env", env)?;
    payload.set_item("code", code)?;
    payload.set_item("side", side)?;
    payload.set_item("order_type", "NORMAL")?;
    payload.set_item("qty", qty)?;
    payload.set_item("price", limit)?;
    payload.set_item("session", rules.get_item("session")?)?;
    payload.set_item("time_in_force", "DAY")?;
    if buy {
        let protection = get(&rules, "protection")?;
        if protection.is_truthy()? {
            payload.set_item("protection", protection)?;
        }
    }
    let preview = engine.call_method1("preview", (owner, payload))?;
    if arm.get_item("expires")?.le(clock.call0()?)? {
        return Err(denied(&error, "校验期间策略授权到期，未提交"));
    }
    let kwargs = PyDict::new(py);
    kwargs.set_item("strategy_arm", arm)?;
    engine.call_method(
        "commit",
        (
            owner,
            preview.get_item("preview_id")?,
            py.import("uuid")?.call_method0("uuid4")?.str()?,
        ),
        Some(&kwargs),
    )
}
