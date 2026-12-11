//! Horizontal calendar behavior for the main chart. The browser supplies locale month names.
use crate::time_ticks::{civil, milliseconds};
use std::cell::RefCell;

#[no_mangle]
pub extern "C" fn chart_business_day(year: f64, month_index: f64, day: f64) -> f64 {
    // The host handles extraordinary component values with its native Date.UTC.
    if ![year, month_index, day]
        .iter()
        .all(|n| n.is_finite() && n.abs() <= 1e8)
    {
        return f64::NAN;
    }
    let (mut y, m, d) = (year as i64, month_index as i64, day as i64);
    if (0..=99).contains(&y) {
        y += 1900
    }
    y += m.div_euclid(12);
    let m = m.rem_euclid(12) + 1;
    y -= i64::from(m <= 2);
    let era = y.div_euclid(400);
    let y = y.rem_euclid(400);
    let march_month = if m <= 2 { m + 9 } else { m - 3 };
    let days =
        era * 146097 + 365 * y + y / 4 - y / 100 + (153 * march_month + 2) / 5 + d - 1 - 719468;
    if days.abs() > 100_000_000 {
        f64::NAN
    } else {
        (days * 86400) as f64
    }
}

#[no_mangle]
pub extern "C" fn chart_tick_type(weight: i32, time: bool, seconds: bool) -> i32 {
    match weight {
        0 | 10 if time && seconds => 4,
        0 | 10 | 20 | 21 | 22 | 30 | 31 | 32 | 33 if time => 3,
        0 | 10 | 20 | 21 | 22 | 30 | 31 | 32 | 33 | 50 => 2,
        60 => 1,
        70 => 0,
        _ => -1,
    }
}

#[derive(Default)]
struct Label {
    input: Vec<u16>,
    output: Vec<u16>,
}
thread_local! { static LABEL:RefCell<Label>=RefCell::default(); }
#[no_mangle]
pub extern "C" fn chart_date_input(len: usize) -> *mut u16 {
    LABEL.with_borrow_mut(|s| {
        s.input.resize(len, 0);
        s.input.as_mut_ptr()
    })
}

fn digits(value: Option<i64>, width: usize) -> Vec<u16> {
    let Some(value) = value else {
        return "n/a".encode_utf16().collect();
    };
    let padded = format!("0000{value}");
    padded[padded.len() - width..].encode_utf16().collect()
}

fn replace(text: Vec<u16>, pattern: &[u8], value: &[u16]) -> Vec<u16> {
    let mut next = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].len() >= pattern.len()
            && text[i..]
                .iter()
                .zip(pattern)
                .all(|(ch, p)| *ch == u16::from(*p))
        {
            next.extend_from_slice(value);
            i += pattern.len();
        } else {
            next.push(text[i]);
            i += 1
        }
    }
    next
}

#[no_mangle]
pub extern "C" fn chart_date_label(
    seconds: f64,
    format: usize,
    long: usize,
    clock: u8,
) -> *const u16 {
    LABEL.with_borrow_mut(|s| {
        let time = milliseconds(seconds);
        let date = time.map(|ms| civil(ms.div_euclid(86400000)));
        let mut text = s.input[..format].to_vec();
        for (pattern, value) in [
            (b"yyyy".as_slice(), digits(date.map(|d| d.0), 4)),
            (b"yy", digits(date.map(|d| d.0 % 100), 2)),
            (b"MMMM", s.input[format..format + long].to_vec()),
            (b"MMM", s.input[format + long..].to_vec()),
            (b"MM", digits(date.map(|d| d.1), 2)),
            (b"dd", digits(date.map(|d| d.2), 2)),
        ] {
            text = replace(text, pattern, &value);
        }
        if clock > 0 {
            text.extend([32, 32, 32]);
            let day = time.map(|ms| ms.rem_euclid(86400000) / 1000);
            text.extend(digits(day.map(|n| n / 3600), 2));
            text.push(58);
            text.extend(digits(day.map(|n| n / 60 % 60), 2));
            if clock == 2 {
                text.push(58);
                text.extend(digits(day.map(|n| n % 60), 2));
            }
        }
        s.output = text;
        s.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn chart_date_size() -> usize {
    LABEL.with_borrow(|s| s.output.len())
}
