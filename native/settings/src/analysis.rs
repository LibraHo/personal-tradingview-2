//! Analysis menu periods and indicator labels shared by the market and trading entry points.
pub const PERIODS: [&str; 10] = [
    "1m", "5m", "15m", "30m", "60m", "120m", "240m", "1d", "1w", "1mo",
];
pub const LABELS: [(&str, &str); 9] = [
    ("SMA", "MA（5/10/20）"),
    ("EMA", "EMA（5/10/20）"),
    ("MACD", "MACD（12/26/9）"),
    ("RSI", "RSI（14）"),
    ("BOLL", "布林带（20, 2）"),
    ("ATR", "ATR（14）"),
    ("VOLUME", "成交量与均量（14）"),
    ("VORTEX", "Vortex（14）"),
    ("CHIEF_RESONANCE_PANE", "主力共振 · 副图（不复权）"),
];

pub fn reference_periods<'a>(
    periods: &[&'a str],
    cn: bool,
    period: &str,
) -> Option<(Vec<&'a str>, Vec<&'a str>)> {
    let anchor = if cn && period == "240m" { "1d" } else { period };
    let start = periods.iter().position(|p| *p == anchor)? + 1;
    let higher: Vec<_> = periods[start..]
        .iter()
        .copied()
        .filter(|p| !cn || *p != "240m")
        .collect();
    let defaults = ["60m", "1d", "1w", "1mo"]
        .into_iter()
        .filter(|p| higher.contains(p))
        .take(2)
        .collect();
    Some((higher, defaults))
}
