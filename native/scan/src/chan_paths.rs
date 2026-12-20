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

// Conditional alternatives, ordered top to bottom on the chart. A completed
// lower-level retest is required before classifying a third point.
pub fn branches(lo: f64, hi: f64, close: f64, up: bool) -> Value {
    let inward = if up { close < lo } else { close > hi };
    let outside = close > hi || close < lo;
    let keep = if outside { "回到中枢" } else if up { "冲高回落" } else { "下探回升" };
    let buy = ("观察 B3", "次级别向上离开，首次回试完成且低点高于上沿，才观察三买。回到中枢则排除。");
    let sell = ("观察 S3", "次级别向下离开，首次反抽完成且高点低于下沿，才观察三卖。回到中枢则排除。");
    let inside = (keep, if up { "上试未越过上沿，回落仍在中枢内。" } else { "下探未跌出下沿，回升仍在中枢内。" });
    let routes = if inward && up {
        [("再试上沿","反抽收复下沿，继续上试上沿。越过后再看回试。"), ("回到中枢","反抽进入中枢，继续震荡，排除本次三卖。"), sell]
    } else if inward {
        [buy, ("回到中枢","回落进入中枢，继续震荡，排除本次三买。"), ("再试下沿","回落失守上沿，继续下探下沿。跌出后再看反抽。")]
    } else if up {
        [buy, ("回到中枢","上方回试重新进入中枢，本次不构成三买。"),
         if outside {("回落加深","回到中枢后再试下沿，跌出后重新观察反抽。")} else {inside}]
    } else {
        [if outside {("反弹延伸","收复下沿后再试上沿，越过后重新观察回试。")} else {inside},
         ("回到中枢","下方反抽重新进入中枢，本次不构成三卖。"),sell]
    };
    json!({"first":match (up,close < lo,close > hi) {
        (true,true,_)=>"先反抽", (true,_,true)=>"继续上行", (true,_,_)=>"先反弹",
        (false,_,true)=>"先回试", (false,true,_)=>"继续下行", _=>"先下探"
    },"routes":routes})
}
