//! Exchange-local boundaries shared by the quote worker and the HTTP reader.
use crate::monitor_clock::{market_zone, stamp};
use chrono::NaiveDate;

pub const SETTLE_SECONDS: i64 = 2;
pub const FORMING: &str = "等待常规开盘后5分钟收线";

pub fn times(us: bool, date: NaiveDate) -> Option<(i64, i64, i64, i64)> {
    let zone = market_zone(us);
    Some((
        stamp(date, 570, zone)?,
        stamp(date, 575, zone)?,
        stamp(date, if us { 960 } else { 900 }, zone)?,
        stamp(date.succ_opt()?, 0, zone)? - 1,
    ))
}

pub fn ttl(today: bool, missing: bool) -> i64 {
    if today && missing {
        30
    } else {
        900
    }
}

pub fn key(scope: &str, symbol: &str, day: &str) -> String {
    format!("opening-range.{scope}.{symbol}.{day}")
}
