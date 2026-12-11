//! Market, session and tick rules for the existing US order ticket.
type Check = Result<(), &'static str>;

pub fn session(simulated: bool, side: &str, kind: &str, session: &str, tif: &str) -> Check {
    if !matches!(session, "RTH" | "ETH" | "OVERNIGHT" | "ALL") || !matches!(tif, "DAY" | "GTC") {
        return Err("交易时段或有效期不正确");
    }
    let ordinary = matches!(kind, "NORMAL" | "MARKET");
    if simulated && (!ordinary || session != "RTH" || tif != "DAY") {
        return Err("模拟交易第一版仅支持常规时段、当日有效的限价/市价单");
    }
    if session != "RTH" && kind != "NORMAL" {
        return Err("盘前盘后及夜盘仅开放限价单；止损只开放常规时段");
    }
    if !ordinary && side != "SELL" {
        return Err("第一版条件单仅用于卖出已有多头持仓");
    }
    Ok(())
}

pub fn option(kind: &str, session: &str, tif: &str) -> Check {
    if matches!(kind, "NORMAL" | "STOP" | "STOP_LIMIT") && session == "RTH" && tif == "DAY" {
        Ok(())
    } else {
        Err("期权仅开放 RTH / DAY 单腿限价及实盘多头止损")
    }
}

/// Call only after the V1 positive decimal check and conversion to float.
/// The largest supported price (1e8) times the finest scale (1e4) is below 2^53.
pub fn tick(value: f64, scale: f64) -> bool {
    (value * scale).round() / scale == value
}

pub fn trailing(mode: &str, value: f64, snapshot: f64) -> Check {
    if mode == "PERCENTAGE" {
        if value >= 100.0 {
            return Err("移动止损百分比必须小于 100");
        }
        if !tick(value, 100.0) {
            return Err("移动止损百分比最多两位小数");
        }
    } else {
        if value >= snapshot {
            return Err("移动止损金额须低于当前价格");
        }
        if !tick(value, 10_000.0) {
            return Err("移动止损金额最多四位小数");
        }
    }
    Ok(())
}

/// Percentage distance from the signal's unadjusted closing price.
pub fn signal_deviation(price: f64, basis: f64) -> f64 {
    (price / basis - 1.).abs() * 100.
}

/// Automatic orders round away from the quote at the tick size for the offset price.
pub fn strategy_limit(last: f64, offset_percent: f64, buy: bool) -> Option<f64> {
    let direction = if buy { 1. } else { -1. };
    let raw = last * (1. + offset_percent / 100. * direction);
    let step = if raw >= 1. { 100. } else { 10000. };
    let ticks = raw * step;
    if !ticks.is_finite() || ticks.abs() > (1_u64 << 53) as f64 {
        return None;
    }
    let integer = if buy {
        (ticks - 1e-8).ceil()
    } else {
        (ticks + 1e-8).floor()
    };
    Some(if integer == 0. { 0. } else { integer / step })
}
