//! The scanner's Markdown alert as stored in each channel's durable outbox.
use chrono::{Datelike, TimeZone};
use chrono_tz::Asia::Shanghai;

fn shortened(text: &str, size: usize) -> &str {
    &text[..text.char_indices().nth(size).map_or(text.len(), |(p, _)| p)]
}

pub fn stamp(seconds: Option<f64>, fallback: &str) -> String {
    let date = seconds.filter(|s| s.is_finite()).and_then(|s| {
        // CPython rounds fractions to microseconds, including at the day boundary.
        let micros = (s.fract() * 1e6).round_ties_even() as i64;
        let second = (s.trunc() as i64).checked_add(micros.div_euclid(1_000_000))?;
        Shanghai
            .timestamp_opt(second, (micros.rem_euclid(1_000_000) * 1000) as u32)
            .single()
    });
    if let Some(d) = date
        .filter(|d| (1..=9999).contains(&d.year()) && (1..=9999).contains(&d.naive_utc().year()))
    {
        return format!("{}-{}", d.year(), d.format("%m-%d %H:%M:%S"));
    }
    shortened(fallback, 100).to_owned()
}

pub struct Notice<'a> {
    pub symbol: &'a str,
    pub name: &'a str,
    pub period: &'a str,
    pub confirmed: bool,
    pub delayed: bool,
    pub candle: &'a str,
    pub detected: &'a str,
    pub monitor: &'a str,
    pub event: &'a str,
    pub link: &'a str,
}
pub fn message(n: Notice<'_>) -> (String, String) {
    let state = match (n.delayed, n.confirmed) {
        (false, true) => "收盘确认",
        (false, false) => "盘中预览",
        (true, true) => "历史补发 · 收盘确认",
        (true, false) => "历史补发 · 盘中预览",
    };
    let title = format!("NAS Market · {} · {state}", n.symbol);
    let mut body=format!("### {}\n\n标的：{} · 周期：{}\n\n状态：{state}\n\nK 线时间（北京时间）：{}\n\n检测时间（北京时间）：{}\n\n监控：{}\n\n事件：{}",
        n.name,n.symbol,n.period,n.candle,n.detected,n.monitor,n.event);
    if n.link.starts_with("https://") {
        body.push_str("\n\n图表：");
        body.push_str(n.link);
    }
    (
        shortened(&title, 100).to_owned(),
        shortened(&body, 12000).to_owned(),
    )
}
