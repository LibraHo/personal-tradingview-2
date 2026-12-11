//! Normalize PLACE and MODIFY inputs before the preview or any broker mutation.
//! Decimal input parsing and the exchange clock share the existing adapter.
use crate::order_preview::{denied, get};
use nas_market_trading::order;
use pyo3::{
    prelude::*,
    types::{PyDict, PyModule},
};

struct Checks<'py> {
    api: Bound<'py, PyModule>,
    error: Bound<'py, PyAny>,
}

impl<'py> Checks<'py> {
    fn error(&self, msg: &str) -> PyErr {
        denied(&self.error, msg)
    }

    fn number(
        &self,
        data: &Bound<'py, PyAny>,
        field: &str,
        label: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.api
            .getattr("number")?
            .call1((get(data, field)?, label))
    }

    fn price(&self, data: &Bound<'py, PyAny>, field: &str, label: &str) -> PyResult<f64> {
        self.api
            .getattr("price")?
            .call1((get(data, field)?, label))?
            .extract()
    }

    fn option(
        &self,
        out: &Bound<'py, PyDict>,
        quote: &Bound<'py, PyAny>,
        kind: &str,
        session: &str,
        tif: &str,
    ) -> PyResult<()> {
        order::option(kind, session, tif).map_err(|s| self.error(s))?;
        if !get(quote, "stock_type")?.eq("OPTION")? || !get(quote, "option_valid")?.is_truthy()? {
            return Err(self.error("无法确认期权合约信息"));
        }
        if !get(quote, "option_standard_type")?.eq("STANDARD")? {
            return Err(self.error("无法确认标准合约，暂不开放调整合约"));
        }
        for key in [
            "option_contract_size",
            "option_contract_multiplier",
            "lot_size",
        ] {
            if !self.number(quote, key, "期权合约乘数")?.eq(100)? {
                return Err(self.error("仅开放标准 100 股交割的股票/ETF 期权；合约乘数不匹配"));
            }
        }
        let expiry = get(quote, "strike_time")?;
        let expired = self.api.getattr("_option_expired")?.call1((&expiry,))?;
        if expired.is_truthy()? {
            return Err(self.error("期权合约已到期"));
        }
        out.set_item("security_type", "OPTION")?;
        out.set_item("multiplier", 100)?;
        out.set_item("option_type", get(quote, "option_type")?)?;
        out.set_item("expiry", expiry)?;
        out.set_item("strike_price", get(quote, "option_strike_price")?)?;
        out.set_item("underlying", get(quote, "stock_owner")?)?;
        Ok(())
    }

    fn prices(
        &self,
        data: &Bound<'py, PyDict>,
        out: &Bound<'py, PyDict>,
        kind: &str,
        current: f64,
        option: bool,
    ) -> PyResult<f64> {
        let limit = if matches!(kind, "NORMAL" | "STOP_LIMIT") {
            let price = self.price(data, "price", "价格")?;
            out.set_item("price", price)?;
            price
        } else {
            0.0
        };
        let mut trigger = 0.0;
        if matches!(kind, "STOP" | "STOP_LIMIT") {
            trigger = self.price(data, "aux_price", "触发价")?;
            if trigger >= current {
                return Err(self.error("卖出止损触发价须低于最新快照价格"));
            }
            if kind == "STOP_LIMIT" && limit > trigger {
                return Err(self.error("卖出止损限价不得高于触发价"));
            }
            out.set_item("aux_price", trigger)?;
        }
        if matches!(kind, "TRAILING_STOP" | "TRAILING_STOP_LIMIT") {
            let mode = data.call_method1("get", ("trail_type", "PERCENTAGE"))?;
            let label = checked_label(&mode)?;
            if !matches!(label.as_str(), "PRICE" | "PERCENTAGE") {
                return Err(self.error("移动止损类型不正确"));
            }
            let value = self
                .number(data, "trail_value", "移动距离")?
                .extract::<f64>()?;
            order::trailing(&label, value, current).map_err(|s| self.error(s))?;
            out.set_item("trail_type", mode)?;
            out.set_item("trail_value", value)?;
            if kind == "TRAILING_STOP_LIMIT" {
                let spread = self.price(data, "trail_spread", "限价偏移")?;
                if !order::tick(spread, 1000.) {
                    return Err(self.error("限价偏移最多三位小数"));
                }
                out.set_item("trail_spread", spread)?;
            }
        }
        let reference = if kind == "NORMAL" { limit } else { current };
        out.set_item("reference_price", reference)?;
        if option && (!order::tick(limit, 100.) || !order::tick(trigger, 100.)) {
            return Err(self.error("美股期权价格最多两位小数"));
        }
        Ok(reference)
    }
}

// Python set membership rejects unhashable JSON objects before reporting an
// unsupported enum. Preserve that error and short-circuit order.
fn checked_label(value: &Bound<'_, PyAny>) -> PyResult<String> {
    value.hash()?;
    Ok(value.extract().unwrap_or_default())
}

#[pyfunction]
pub fn trade_normalize<'py>(
    py: Python<'py>,
    engine: &Bound<'py, PyAny>,
    data: &Bound<'py, PyDict>,
) -> PyResult<Bound<'py, PyDict>> {
    let api = py.import("app.trading")?;
    let check = Checks {
        error: api.getattr("TradeError")?,
        api,
    };
    let account = data.call_method1("get", ("acc_id", ""))?.str()?;
    let env = get(data, "env")?;
    engine.call_method1("account", (&account, &env))?;
    let code = data
        .call_method1("get", ("code", ""))?
        .str()?
        .call_method0("upper")?;
    if check
        .api
        .getattr("SYMBOL")?
        .call_method1("fullmatch", (&code,))?
        .is_none()
    {
        return Err(check.error("请输入有效的美股股票、ETF 或期权合约代码"));
    }
    let side = checked_label(&get(data, "side")?)?;
    let invalid_order = || check.error("不支持此买卖方向或订单类型");
    if !matches!(side.as_str(), "BUY" | "SELL") {
        return Err(invalid_order());
    }
    let kind = checked_label(&get(data, "order_type")?)?;
    if !matches!(
        kind.as_str(),
        "NORMAL" | "MARKET" | "STOP" | "STOP_LIMIT" | "TRAILING_STOP" | "TRAILING_STOP_LIMIT"
    ) {
        return Err(invalid_order());
    }
    let qty = check.number(data, "qty", "股数")?;
    let whole = qty.call_method0("__int__")?;
    let max_shares = engine.getattr("max_shares")?;
    if !qty.eq(&whole)? || qty.gt(&max_shares)? {
        return Err(check.error(&format!("仅支持整股，单笔不超过 {} 股", max_shares.str()?)));
    }
    let session = checked_label(&data.call_method1("get", ("session", "RTH"))?)?;
    if !matches!(session.as_str(), "RTH" | "ETH" | "OVERNIGHT" | "ALL") {
        return Err(check.error("交易时段或有效期不正确"));
    }
    let tif = checked_label(&data.call_method1("get", ("time_in_force", "DAY"))?)?;
    order::session(env.eq("SIMULATE")?, &side, &kind, &session, &tif)
        .map_err(|s| check.error(s))?;
    let out = PyDict::new(py);
    out.set_item("acc_id", account)?;
    out.set_item("env", &env)?;
    out.set_item("code", &code)?;
    out.set_item("side", &side)?;
    out.set_item("order_type", &kind)?;
    out.set_item("qty", &whole)?;
    out.set_item("session", &session)?;
    out.set_item("time_in_force", &tif)?;
    out.set_item("price", 0)?;
    let ordinary = matches!(kind.as_str(), "NORMAL" | "MARKET");
    if get(data, "close_position")?.is_truthy()? {
        if side != "SELL" || !ordinary {
            return Err(check.error("平仓仅支持卖出限价单或市价单"));
        }
        out.set_item("close_position", true)?;
    }
    let quote = engine.call_method1("quote", (&code,))?;
    let invalid_quote = || check.error("券商行情缺少匹配的证券代码或类型，无法确认交易标的");
    if !get(&quote, "code")?.eq(&code)? {
        return Err(invalid_quote());
    }
    let security = checked_label(&get(&quote, "stock_type")?)?;
    if !matches!(security.as_str(), "STOCK" | "ETF" | "OPTION") {
        return Err(invalid_quote());
    }
    let option = security == "OPTION"
        || !check
            .api
            .getattr("OPTION_SYMBOL")?
            .call_method1("fullmatch", (&code,))?
            .is_none();
    if option {
        check.option(&out, &quote, &kind, &session, &tif)?;
    }
    let current = check
        .number(&quote, "last_price", "行情价格")?
        .extract::<f64>()?;
    if kind == "MARKET" {
        if !get(&quote, "market_state")?.eq("AFTERNOON")? {
            return Err(check.error("当前不在美股常规交易时段，禁止提交市价单"));
        }
        let age = check
            .api
            .getattr("quote_age_seconds")?
            .call1((get(&quote, "update_time")?,))?
            .extract::<f64>()?;
        if age < -2. || age > 5. {
            return Err(check.error("快照超过 5 秒，市价单暂不可用；请使用明确价格的限价单"));
        }
    }
    let reference = check.prices(data, &out, &kind, current, option)?;
    let multiplier = if option { 100. } else { 1. };
    let gross = reference * whole.extract::<f64>()? * multiplier;
    let estimate = py.import("builtins")?.getattr("round")?.call1((gross, 2))?;
    out.set_item("estimate", &estimate)?;
    let max_notional = engine.getattr("max_notional")?;
    if estimate.gt(&max_notional)? {
        let limit = max_notional.call_method1("__format__", ("g",))?;
        return Err(check.error(&format!("单笔估算金额超过 ${limit} 上限")));
    }
    let protection = get(data, "protection")?;
    if !protection.is_none() {
        if !env.eq("REAL")? || side != "BUY" || !ordinary || session != "RTH" || tif != "DAY" {
            return Err(check.error("成交后自动止损仅支持实盘、常规时段、当日有效的买入单"));
        }
        if !get(&quote, "market_state")?.eq("AFTERNOON")? {
            return Err(check.error("请在美股常规交易时段提交带自动止损的买单"));
        }
        let config = check.api.getattr("stop_config")?.call1((protection,))?;
        out.set_item("protection", &config)?;
        if option {
            config.set_item("option", true)?;
            if !order::tick(config.get_item("tolerance")?.extract()?, 100.) {
                return Err(check.error("期权止损容限最多两位小数"));
            }
        }
        let prices = check
            .api
            .getattr("stop_prices")?
            .call1((reference, &config))?;
        if option && prices.get_item(0)?.ge(current.min(reference))? {
            return Err(check.error("期权止损触发价须低于最新快照和买入限价"));
        }
    }
    Ok(out)
}
