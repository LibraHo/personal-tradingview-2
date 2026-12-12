//! Shared wire fields of Qot_Common.KLine.
use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct WireBar {
    #[prost(string, tag = "1")]
    pub time: String,
    #[prost(bool, tag = "2")]
    pub blank: bool,
    #[prost(double, optional, tag = "3")]
    pub high: Option<f64>,
    #[prost(double, optional, tag = "4")]
    pub open: Option<f64>,
    #[prost(double, optional, tag = "5")]
    pub low: Option<f64>,
    #[prost(double, optional, tag = "6")]
    pub close: Option<f64>,
    #[prost(double, tag = "7")]
    pub last_close: f64,
    #[prost(int64, optional, tag = "8")]
    pub volume: Option<i64>,
    #[prost(double, optional, tag = "9")]
    pub turnover: Option<f64>,
    #[prost(double, tag = "10")]
    pub turnover_rate: f64,
    #[prost(double, tag = "11")]
    pub pe: f64,
    #[prost(double, optional, tag = "14")]
    pub fractional_volume: Option<f64>,
}

/// Preserve the order used by the chart and historical download menu.
pub const PERIODS: [(&str, &str); 10] = [
    ("1m", "K_1M"),
    ("5m", "K_5M"),
    ("15m", "K_15M"),
    ("30m", "K_30M"),
    ("60m", "K_60M"),
    ("120m", "K_120M"),
    ("240m", "K_240M"),
    ("1d", "K_DAY"),
    ("1w", "K_WEEK"),
    ("1mo", "K_MON"),
];

pub fn hourly_source(symbol: &str, period: &str) -> bool {
    symbol.starts_with("US.") && matches!(period, "120m" | "240m")
}

/// The chart period is not always a physical OpenD subscription. US hourly
/// aggregation and the mainland four-hour alias share existing channels.
pub fn channel(symbol: &str, period: &str) -> Option<&'static str> {
    if hourly_source(symbol, period) {
        return Some("K_60M");
    }
    if period == "240m" && (symbol.starts_with("SH.") || symbol.starts_with("SZ.")) {
        return Some("K_DAY");
    }
    PERIODS
        .iter()
        .find_map(|&(p, k)| (p == period).then_some(k))
}

/// Grouped SDK callbacks can carry either period labels or SDK enum names.
pub fn push_period(kind: &str) -> Option<&'static str> {
    let label = kind.replace("K_", "").to_ascii_lowercase();
    match label.as_str() {
        "day" => Some("1d"),
        "week" => Some("1w"),
        "mon" => Some("1mo"),
        _ => PERIODS
            .iter()
            .find_map(|&(period, _)| (period == label).then_some(period)),
    }
}
