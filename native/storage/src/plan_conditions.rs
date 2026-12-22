//! Indicator parameter defaults and signal bounds shared by both ledger entry points.
pub enum DefaultParam {
    Number(i32),
    Periods,
    Session,
}
use DefaultParam::{Number as N, Periods, Session};

pub const BBI_PERIODS: [i32; 4] = [3, 6, 12, 24];
pub fn defaults(source: &str) -> Option<&'static [(&'static str, DefaultParam)]> {
    Some(match source {
        "SIXPULSE" => &[
            ("fast", N(8)),
            ("slow", N(13)),
            ("signal", N(5)),
            ("kdjPeriod", N(8)),
            ("smoothK", N(3)),
            ("smoothD", N(3)),
            ("rsiFast", N(5)),
            ("rsiSlow", N(13)),
            ("lwrPeriod", N(13)),
            ("lwrSmooth1", N(3)),
            ("lwrSmooth2", N(3)),
            ("bbi1", N(3)),
            ("bbi2", N(6)),
            ("bbi3", N(12)),
            ("bbi4", N(24)),
            ("mtmFast", N(5)),
            ("mtmFastSmooth", N(3)),
            ("mtmSlow", N(13)),
            ("mtmSlowSmooth", N(8)),
        ],
        "BOLL" => &[("period", N(20)), ("stddev", N(2))],
        "SMA" | "EMA" => &[("period", N(20))],
        "BBI" => &[("periods", Periods)],
        "VWAP" => &[("reset", Session)],
        "MACD" => &[("fast", N(12)), ("slow", N(26)), ("signal", N(9))],
        "RSI" => &[("period", N(14))],
        "PRICE" | "CHANLUN" => &[],
        _ => return None,
    })
}

pub fn signal_error(
    source: &str,
    signal: &str,
    line: &str,
    threshold: f64,
    unknown_param: bool,
) -> Option<&'static str> {
    if source == "CHANLUN" {
        let structural = matches!(signal.strip_suffix("_LOCKED").unwrap_or(signal),
            "B1"|"B2"|"B2S"|"B3"|"S1"|"S2"|"S2S"|"S3");
        let divergence = matches!(signal,
            "DIV_TOP_LOCKED"|"DIV_BOTTOM_LOCKED"|"TREND_TOP_LOCKED"|"TREND_BOTTOM_LOCKED"|
            "RANGE_TOP_LOCKED"|"RANGE_BOTTOM_LOCKED");
        return (!(structural || divergence) || line!="main" || unknown_param)
            .then_some("请选择有效的缠论结构信号");
    }
    let allowed = match source {
        "SIXPULSE" => ["reds", "greens"],
        "MACD" => ["bullish", "bearish"],
        _ => ["above", "below"],
    };
    if !allowed.contains(&signal) || unknown_param {
        return Some("指标、条件或参数不匹配");
    }
    match source {
        "SIXPULSE" if threshold.fract() != 0. || !(1.0..=6.).contains(&threshold) => {
            Some("六脉红绿数须为 1–6 的整数")
        }
        "RSI" if !(0. < threshold && threshold < 100.) => Some("RSI 阈值须在 0–100 之间"),
        "PRICE" if threshold <= 0. => Some("价格条件须大于零"),
        "BOLL" if !matches!(line, "upper" | "mid" | "lower") => Some("请选择布林上轨、中轨或下轨"),
        _ => None,
    }
}
