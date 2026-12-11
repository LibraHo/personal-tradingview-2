//! Standard-contract selection and account-aware whole-contract sizing. Neither
//! operation submits an order. Use Decimal for V1 cash, fees and floor division.
use crate::order_numbers::trade_number;
use crate::order_preview::{denied, get};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyTuple},
};

fn reject<T>(py: Python<'_>, msg: &str) -> PyResult<T> {
    Err(denied(
        &py.import("app.trading")?.getattr("TradeError")?,
        msg,
    ))
}
fn or_zero(value: Bound<'_, PyAny>) -> PyResult<Bound<'_, PyAny>> {
    if value.is_truthy()? {
        Ok(value)
    } else {
        Ok(0i32.into_pyobject(value.py())?.into_any())
    }
}

#[pyfunction]
pub fn nearest_option<'py>(
    py: Python<'py>,
    engine: &Bound<'py, PyAny>,
    code: &Bound<'py, PyAny>,
    expiry: &Bound<'py, PyAny>,
    direction: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let stock_symbol = py.import("app.trading")?.getattr("STOCK_SYMBOL")?;
    if stock_symbol.call_method1("fullmatch", (code,))?.is_none() {
        return reject(py, "请先选择正股、到期日和 Call / Put");
    }
    direction.hash()?;
    if !(direction.eq("CALL")? || direction.eq("PUT")?) || !expiry.is_truthy()? {
        return reject(py, "请先选择正股、到期日和 Call / Put");
    }
    let quote = engine.call_method1("quote", (code,))?;
    let kind = get(&quote, "stock_type")?;
    kind.hash()?;
    if !(kind.eq("STOCK")? || kind.eq("ETF")?) {
        return reject(py, "当前仅支持股票和 ETF 的期权");
    }
    let basis =
        trade_number(py, &get(&quote, "last_price")?, "正股价格", true)?.extract::<f64>()?;
    let chain = engine.call_method1("option_chain", (code, expiry))?;
    let mut selectable = Vec::new();
    for row in chain.get_item("contracts")?.try_iter()? {
        let row = row?;
        if !get(&row, "option_type")?.eq(direction)?
            || !get(&row, "option_standard_type")?.eq("STANDARD")?
        {
            continue;
        }
        let strike = get(&row, "strike_price")?;
        if !(strike.is_instance_of::<PyInt>() || strike.is_instance_of::<PyFloat>()) {
            continue;
        }
        let value = strike.extract::<f64>()?;
        if !value.is_finite() || value <= 0. {
            continue;
        }
        selectable.push((row, strike, value));
    }
    let mut best: Option<(Bound<'py, PyTuple>, Bound<'py, PyAny>)> = None;
    for (row, strike, value) in selectable {
        let key = ((value - basis).abs(), strike, row.get_item("code")?).into_pyobject(py)?;
        if let Some((lowest, _)) = &best {
            if !key.as_any().lt(lowest)? {
                continue;
            }
        }
        best = Some((key, row));
    }
    let Some((_, row)) = best else {
        return reject(py, "该到期日没有可用的标准合约");
    };
    let result = PyDict::new(py);
    result.set_item("contract", row)?;
    result.set_item("underlying_price", basis)?;
    result.set_item("update_time", get(&quote, "update_time")?)?;
    result.set_item("market_state", get(&quote, "market_state")?)?;
    Ok(result)
}

struct Sizing<'py> {
    engine: Bound<'py, PyAny>,
    order: Bound<'py, PyAny>,
    result: Bound<'py, PyDict>,
    unit: Bound<'py, PyAny>,
    decimal: Bound<'py, PyAny>,
    denominator: i64,
}
impl<'py> Sizing<'py> {
    fn max_notional(&self) -> PyResult<Bound<'py, PyAny>> {
        self.decimal
            .call1((self.engine.getattr("max_notional")?.str()?,))
    }

    fn buy(&self, acc: &Bound<'py, PyAny>, env: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let py = self.engine.py();
        let broker = self.engine.getattr("broker")?;
        let funds = broker.call_method1("funds", (acc, env))?;
        if !funds.is_truthy()? {
            return reject(py, "未返回美元现金，无法测算仓位");
        }
        let row = funds.get_item(0)?;
        let mut raw = get(&row, "usd_cash")?;
        if raw.is_none() {
            raw = get(&row, "cash")?;
        }
        let cash = trade_number(py, &raw, "美元现金", false)?;
        if cash.le(0)? {
            return reject(py, "美元现金不足，不使用融资或其他币种购买期权");
        }
        let fee = py
            .import("os")?
            .call_method1("getenv", ("TRADING_OPTION_FEE_RESERVE_USD", "5"))?;
        let reserve = trade_number(py, &fee, "费用预留", false)?;
        let zero = self.decimal.call1((0,))?;
        let reserve = if reserve.gt(&zero)? {
            reserve
        } else {
            zero.clone()
        };
        let cap = self.max_notional()?;
        let budget = cash.div(self.denominator)?;
        let budget = if cap.lt(&budget)? { cap } else { budget };
        let available = budget.sub(&reserve)?;
        let available = if available.gt(&zero)? {
            available
        } else {
            zero
        };
        let qty = available.floor_div(&self.unit)?.call_method0("__int__")?;
        let capacity = broker.call_method1("capacity", (&self.order,))?;
        let raw = or_zero(get(&capacity, "max_cash_buy")?)?;
        let rounding = PyDict::new(py);
        rounding.set_item("rounding", "ROUND_FLOOR")?;
        let cash_qty = trade_number(py, &raw, "券商现金购买能力", false)?
            .call_method("to_integral_value", (), Some(&rounding))?
            .call_method0("__int__")?;
        self.result.set_item("cash_basis", cash.extract::<f64>()?)?;
        self.result.set_item("budget", budget.extract::<f64>()?)?;
        self.result
            .set_item("fee_reserve", reserve.extract::<f64>()?)?;
        self.result
            .set_item("broker_max_cash_contracts", &cash_qty)?;
        py.import("builtins")?
            .call_method1("min", (qty, cash_qty, self.engine.getattr("max_shares")?))
    }

    fn sell(
        &self,
        acc: &Bound<'py, PyAny>,
        env: &Bound<'py, PyAny>,
        code: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = self.engine.py();
        let mut holding = None;
        for row in self
            .engine
            .getattr("broker")?
            .call_method1("positions", (acc, env))?
            .try_iter()?
        {
            let row = row?;
            if row.get_item("code")?.eq(code)? {
                holding = Some(row);
                break;
            }
        }
        let Some(pos) = holding else {
            return reject(py, "没有可卖出的多头期权");
        };
        if !pos.is_truthy()?
            || get(&pos, "position_side")?.eq("SHORT")?
            || py
                .import("builtins")?
                .call_method1("float", (or_zero(get(&pos, "qty")?)?,))?
                .le(0)?
        {
            return reject(py, "没有可卖出的多头期权");
        }
        let available = trade_number(py, &or_zero(get(&pos, "can_sell_qty")?)?, "可卖张数", false)?
            .call_method0("__int__")?
            .extract::<i64>()?
            .max(0);
        self.result.set_item("available", available)?;
        let max_qty = self
            .max_notional()?
            .floor_div(&self.unit)?
            .call_method0("__int__")?;
        py.import("builtins")?.call_method1(
            "min",
            (
                available / self.denominator,
                self.engine.getattr("max_shares")?,
                max_qty,
            ),
        )
    }
}

#[pyfunction]
pub fn option_size<'py>(
    py: Python<'py>,
    engine: &Bound<'py, PyAny>,
    acc: &Bound<'py, PyAny>,
    env: &Bound<'py, PyAny>,
    code: &Bound<'py, PyAny>,
    side: &Bound<'py, PyAny>,
    fraction: &Bound<'py, PyAny>,
    limit: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    fraction.hash()?;
    let denominator = match fraction.extract::<String>().as_deref() {
        Ok("1/4") => 4,
        Ok("1/3") => 3,
        Ok("1/2") => 2,
        Ok("1") => 1,
        _ => return reject(py, "仓位比例仅支持 1/4、1/3、半仓和全仓"),
    };
    side.hash()?;
    let buy = side.eq("BUY")?;
    if !buy && !side.eq("SELL")? {
        return reject(py, "仓位比例仅支持 1/4、1/3、半仓和全仓");
    }
    let draft = PyDict::new(py);
    for (k, v) in [
        ("acc_id", acc),
        ("env", env),
        ("code", code),
        ("side", side),
        ("price", limit),
    ] {
        draft.set_item(k, v)?;
    }
    draft.set_item("order_type", "NORMAL")?;
    draft.set_item("qty", 1)?;
    draft.set_item("session", "RTH")?;
    draft.set_item("time_in_force", "DAY")?;
    let order = engine.call_method1("normalize", (draft,))?;
    if !get(&order, "security_type")?.eq("OPTION")? {
        return reject(py, "该测算只用于期权");
    }
    let price = order.get_item("price")?;
    let decimal = py.import("decimal")?.getattr("Decimal")?;
    let unit = decimal
        .call1((price.str()?,))?
        .mul(order.get_item("multiplier")?)?;
    let result = PyDict::new(py);
    for (k, v) in [
        ("fraction", fraction),
        ("side", side),
        ("price", &price),
        ("code", code),
    ] {
        result.set_item(k, v)?;
    }
    for k in ["fee_reserve", "cash_basis", "budget"] {
        result.set_item(k, 0)?;
    }
    let sizing = Sizing {
        engine: engine.clone(),
        order,
        result,
        unit,
        decimal,
        denominator,
    };
    let qty = if buy {
        sizing.buy(acc, env)?
    } else {
        sizing.sell(acc, env, code)?
    };
    if qty.lt(1)? {
        return reject(py, "该仓位比例不足一张，或现金/单笔上限不足；不会向上凑单");
    }
    sizing.result.set_item("qty", &qty)?;
    sizing
        .result
        .set_item("estimate", sizing.unit.mul(&qty)?.extract::<f64>()?)?;
    sizing
        .result
        .set_item("as_of", py.import("time")?.call_method0("time")?)?;
    Ok(sizing.result)
}

/// Broker option-chain results keep the original timestamp, 32-key cache eviction
/// and public field order. The host supplies the quote connection and its transport.
#[pyfunction]
pub fn opend_option_book<'py>(
    broker: &Bound<'py, PyAny>,
    ctx: &Bound<'py, PyAny>,
    symbol: &Bound<'py, PyAny>,
    expiry: &Bound<'py, PyAny>,
    fetch: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    use pyo3::types::PyList;
    let py = broker.py();
    let result = PyDict::new(py);
    let contracts = PyList::empty(py);
    if !expiry.is_truthy()? {
        result.set_item("expirations", fetch.call1((broker, ctx, symbol, expiry))?)?;
    } else {
        let cache = broker
            .getattr("option_metadata")?
            .downcast_into::<PyDict>()?;
        let key = (symbol, expiry).into_pyobject(py)?;
        let (stamp, mut rows) = match cache.get_item(&key)? {
            Some(entry) => (entry.get_item(0)?, entry.get_item(1)?),
            None => (0i32.into_pyobject(py)?.into_any(), py.None().into_bound(py)),
        };
        if clock.call0()?.sub(stamp)?.gt(300)? {
            rows = fetch.call1((broker, ctx, symbol, expiry))?;
            if cache.len() >= 32 {
                cache.clear()
            }
            cache.set_item(key, (clock.call0()?, &rows))?;
        }
        result.set_item("expirations", PyList::new(py, [expiry])?)?;
        for row in rows.try_iter()? {
            let row = row?;
            let public = PyDict::new(py);
            for k in [
                "code",
                "name",
                "option_type",
                "strike_price",
                "strike_time",
                "lot_size",
                "option_standard_type",
            ] {
                public.set_item(k, row.call_method1("get", (k,))?)?;
            }
            contracts.append(public)?;
        }
    }
    result.set_item("contracts", contracts)?;
    Ok(result)
}
