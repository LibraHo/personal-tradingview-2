//! Exchange windows shared by the running scheduler and the HTTP monitor view.
use chrono::{
    DateTime, Datelike, Days, Duration, NaiveDate, NaiveDateTime, Offset, TimeZone, Timelike,
};
use chrono_tz::{America::New_York, Asia::Shanghai, Tz};

/// ZoneInfo uses the earlier occurrence of a repeated local time and the
/// pre-transition offset when a wall time falls in a forward clock jump.
pub fn wall_timestamp(zone: Tz, local: NaiveDateTime) -> Option<i64> {
    if let Some(dt) = zone.from_local_datetime(&local).earliest() {
        return Some(dt.timestamp());
    }
    let previous = local.checked_sub_days(Days::new(1))?;
    let offset = zone.from_local_datetime(&previous).single()?.offset().fix();
    Some(local.and_utc().timestamp() - i64::from(offset.local_minus_utc()))
}

pub fn market_zone(us: bool) -> Tz {
    if us {
        New_York
    } else {
        Shanghai
    }
}

type Segment = (i64, i64, &'static str);
pub type Span = (i64, i64, bool);
pub type Window = (f64, f64, &'static str, String, f64, Option<f64>);

pub fn local(now: f64, zone: Tz) -> Option<DateTime<Tz>> {
    if !now.is_finite() {
        return None;
    }
    // datetime.fromtimestamp rounds the fractional second to microseconds.
    let mut seconds = now.trunc() as i64;
    let us = (now.fract() * 1e6).round_ties_even() as i64;
    seconds = seconds.checked_add(us.div_euclid(1_000_000))?;
    let dt = zone
        .timestamp_opt(seconds, (us.rem_euclid(1_000_000) * 1000) as u32)
        .single()?;
    (1..=9999).contains(&dt.year()).then_some(dt)
}

pub fn stamp(date: NaiveDate, minutes: i64, zone: Tz) -> Option<i64> {
    let wall = date
        .and_hms_opt(0, 0, 0)?
        .checked_add_signed(Duration::try_minutes(minutes)?)?;
    wall_timestamp(zone, wall)
}
pub fn segments(us: bool, kind: &str) -> Vec<Segment> {
    if !matches!(kind, "WHOLE" | "MORNING" | "AFTERNOON") {
        return vec![];
    }
    if us {
        let close = if kind == "MORNING" { 780 } else { 960 };
        vec![
            (-240, 240, "all"),
            (240, 570, "extended"),
            (570, close, "regular"),
            (close, if close == 780 { 1020 } else { 1200 }, "extended"),
        ]
    } else {
        [(570, 690, "regular"), (780, 900, "regular")]
            .into_iter()
            .filter(|&(a, _, _)| match kind {
                "MORNING" => a < 780,
                "AFTERNOON" => a >= 780,
                _ => true,
            })
            .collect()
    }
}

pub fn minutes(raw: &str) -> Option<i64> {
    let (h, m) = raw.split_once(':')?;
    let (h, m) = (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(60 * h + m)
}

pub fn regular_bounds(us: bool) -> &'static [(i64, i64)] {
    if us {
        &[(570, 960)]
    } else {
        &[(570, 690), (780, 900)]
    }
}

pub fn default_spans(us: bool) -> Vec<Span> {
    regular_bounds(us)
        .iter()
        .map(|&(a, b)| (a, b, false))
        .collect()
}

pub fn close_times(us: bool) -> (&'static str, &'static str, &'static str) {
    if us {
        ("16:00", "16:05", "13:00")
    } else {
        ("15:00", "15:05", "11:30")
    }
}

pub fn windows(
    market: &str,
    now: f64,
    kind: Option<&str>,
    previous_close: bool,
    close_slot: bool,
    select: bool,
    params: impl FnOnce(bool) -> Option<(Tz, Vec<Span>)>,
) -> Option<Vec<Window>> {
    if !matches!(market, "US" | "CN") {
        return None;
    }
    let us = market == "US";
    let zone = market_zone(us);
    let at = local(if previous_close { now - 60. } else { now }, zone)?;
    let mut trade = at.date_naive();
    if us && at.hour() >= 20 {
        trade = trade.succ_opt()?
    }
    let segments = segments(us, kind.unwrap_or(""));
    if trade.weekday().num_days_from_monday() >= 5 || segments.is_empty() {
        return Some(vec![]);
    }
    let (timezone, spans) = params(us)?;
    let regular_end = segments
        .iter()
        .filter(|s| s.2 == "regular")
        .map(|s| s.1)
        .max()?;
    let close = stamp(trade, regular_end, zone)?;
    let mut sessions = Vec::new();
    for (a, b, mode) in segments {
        sessions.push((stamp(trade, a, zone)?, stamp(trade, b, zone)?, mode));
    }
    let local_day = |utc| {
        timezone
            .timestamp_opt(utc, 0)
            .single()
            .map(|t| t.date_naive())
    };
    let first = local_day(sessions.first()?.0)?.pred_opt()?;
    let last = local_day(sessions.last()?.1)?;
    let mut result = Vec::new();
    let mut push = |a: i64, b: i64, mode: &'static str, regular: Option<i64>| {
        result.push((
            a as f64,
            b as f64,
            mode,
            trade.to_string(),
            b as f64,
            regular.map(|x| x as f64),
        ));
    };
    for (start, end, review) in spans {
        if review {
            push(
                stamp(trade, start.max(regular_end), zone)?,
                stamp(trade, end, zone)?,
                "regular",
                Some(close),
            );
            continue;
        }
        let mut date = first;
        while date <= last {
            let a = stamp(date, start, timezone)?;
            let b = stamp(date, if end < start { end + 1440 } else { end }, timezone)?;
            for &(open, shut, mode) in &sessions {
                if us && timezone == zone && mode != "regular" && (start, end) == (570, 960) {
                    continue;
                }
                let (from, to) = (a.max(open), b.min(shut));
                if from < to {
                    push(
                        from,
                        to,
                        mode,
                        (mode == "extended" && open == close).then_some(close),
                    )
                }
            }
            date = date.succ_opt()?;
        }
    }
    Some(select_windows(result, now, close_slot, select))
}

/// At a shared boundary a closing probe belongs to the preceding session.
/// Its extra minute is a request deadline, not an extension of the session.
pub fn select_windows(
    mut rows: Vec<Window>,
    now: f64,
    close_slot: bool,
    select: bool,
) -> Vec<Window> {
    if !select {
        return rows;
    }
    if close_slot {
        if let Some(index) = rows.iter().position(|w| w.1 <= now && now < w.1 + 60.) {
            let mut finished = rows.swap_remove(index);
            finished.4 = finished.1 + 60.;
            return vec![finished];
        }
    }
    rows.into_iter()
        .find(|w| w.0 <= now && now < w.1)
        .into_iter()
        .collect()
}

pub fn fixed(
    market: &str,
    now: f64,
    kind: Option<&str>,
    name: &str,
    days: &[u32],
    mut times: Vec<String>,
    legacy_windows: bool,
    params: impl FnOnce(bool) -> Option<(Tz, Vec<Span>)>,
) -> Option<bool> {
    let current = local(now, name.parse().ok()?)?;
    if !days.contains(&current.weekday().num_days_from_monday()) {
        return Some(false);
    }
    let us = match market {
        "US" => true,
        "CN" => false,
        _ => return None,
    };
    if name == market_zone(us).name() {
        let (close, legacy, half) = close_times(us);
        if legacy_windows {
            for t in &mut times {
                if t == legacy {
                    *t = close.into()
                }
            }
        }
        if kind == Some("MORNING") && times.iter().any(|t| t == close) {
            let (zone, spans) = params(us)?;
            let mut spans: Vec<_> = spans.into_iter().map(|(a, b, _)| (a, b)).collect();
            spans.sort_unstable();
            let regular = spans == regular_bounds(us);
            if zone == market_zone(us) && regular {
                for t in &mut times {
                    if t == close {
                        *t = half.into()
                    }
                }
            }
        }
    }
    let target = format!("{:02}:{:02}", current.hour(), current.minute());
    Some(times.contains(&target))
}
