use serde_json::{json, Value};

/// Use the latest swing in the direction of departure as the next test.
/// An old center is still a reference for a return, not a fresh breakout.
pub fn thresholds(lo: f64, hi: f64, close: f64, history: &[f64]) -> (f64, f64) {
    let mut upper = hi;
    let mut lower = lo;
    if close > hi {
        upper = history.iter().rev().take(2).copied().fold(close, f64::max);
    } else if close < lo {
        lower = history.iter().rev().take(2).copied().fold(close, f64::min);
    }
    (lower, upper)
}

pub fn conditions(lo: f64, hi: f64, close: f64, history: &[f64]) -> Vec<Value> {
    let (lower, upper) = thresholds(lo, hi, close, history);
    let above = close > hi;
    let below = close < lo;
    let up = if above { "向上延续" } else { "向上突破" };
    let down = if below { "向下延续" } else { "向下跌破" };
    let range = if above || below { "回到中枢" } else { "中枢震荡" };
    let verb = if above || below { "回到" } else { "保持在" };
    vec![
        json!({"name":up, "trigger":format!("放量突破 {upper}，回踩守住"), "invalid":format!("收回 {upper} 下方")}),
        json!({"name":range, "trigger":format!("{verb} {lo} – {hi} 内，量能回落"), "invalid":"放量离开中枢"}),
        json!({"name":down, "trigger":format!("放量跌破 {lower}，反抽受阻"), "invalid":format!("收回 {lower} 上方")}),
    ]
}
