//! OpenD radar cache keys and exchange calendar horizons.
use chrono::{Datelike, Days, NaiveDate};

pub const CREATE:&str="CREATE TABLE IF NOT EXISTS radar_cache (key TEXT PRIMARY KEY, updated REAL NOT NULL, payload TEXT NOT NULL)";
pub const READ: &str = "SELECT updated,payload FROM radar_cache WHERE key=?";
pub const SAVE: &str = "INSERT OR REPLACE INTO radar_cache VALUES(?,?,?)";
pub const DIRECTORY_TTL: i64 = 21600;
pub const MARKET_TTL: i64 = 60;
pub const US_SECTORS: [(&str, &str); 11] = [
    ("XLK", "信息技术"),
    ("XLF", "金融"),
    ("XLE", "能源"),
    ("XLV", "医疗保健"),
    ("XLI", "工业"),
    ("XLY", "可选消费"),
    ("XLP", "必需消费"),
    ("XLC", "通信服务"),
    ("XLB", "原材料"),
    ("XLRE", "房地产"),
    ("XLU", "公用事业"),
];

pub fn calendar_window(anchor: NaiveDate, period: &str) -> Option<(NaiveDate, NaiveDate)> {
    let first = anchor.with_day(1)?;
    let horizon = if matches!(period, "1d" | "1w" | "1mo" | "240m") {
        365
    } else {
        90
    };
    Some((first, first.checked_add_days(Days::new(horizon))?))
}

pub fn calendar_key(
    market: &str,
    first: impl std::fmt::Display,
    end: impl std::fmt::Display,
) -> String {
    format!("calendar:{market}:{first}:{end}")
}
