//! Regular-session close times and confirmation on the market's supplied calendar.
use chrono::{Datelike, Days, Duration, NaiveDate, NaiveDateTime, Offset, TimeZone, Timelike};
use chrono_tz::{America::New_York, Asia::Shanghai, Tz};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString},
};
use std::collections::BTreeMap;

// Provider calendars use canonical YYYY-MM-DD keys. Validate once without
// interpreting locale or allocating a formatted date for the round trip.
pub(super) fn canonical_day(text: &str) -> Option<NaiveDate> {
    let [y1, y2, y3, y4, b'-', m1, m2, b'-', d1, d2] = *text.as_bytes() else {
        return None;
    };
    let digit = |c: u8| c.is_ascii_digit().then(|| u32::from(c - b'0'));
    let year = 1000 * digit(y1)? + 100 * digit(y2)? + 10 * digit(y3)? + digit(y4)?;
    NaiveDate::from_ymd_opt(
        year as i32,
        10 * digit(m1)? + digit(m2)?,
        10 * digit(d1)? + digit(d2)?,
    )
}

pub(super) enum Period {
    Day,
    Week,
    Month,
    Minutes(i64),
}
impl Period {
    pub(super) fn parse(name: &str) -> Option<Self> {
        match name {
            "1d" => Some(Self::Day),
            "1w" => Some(Self::Week),
            "1mo" => Some(Self::Month),
            _ => name
                .strip_suffix('m')?
                .parse::<i64>()
                .ok()
                .filter(|n| (1..=1440).contains(n))
                .map(Self::Minutes),
        }
    }
}

#[derive(Clone, Copy)]
enum DayKind {
    Whole,
    Morning,
    Closed,
}

enum Failure {
    MissingPeriod,
    MissingDay(NaiveDate),
    Unsupported,
}

struct Session<'a> {
    zone: Tz,
    us: bool,
    period: Period,
    days: &'a BTreeMap<NaiveDate, DayKind>,
}

type Times = (i64, i64, bool); // open, close, whether close is a calculated timestamp

impl Session<'_> {
    fn zoned(&self, local: NaiveDateTime) -> Result<i64, Failure> {
        wall_timestamp(self.zone, local).ok_or(Failure::Unsupported)
    }
    fn last_day(&self, day: NaiveDate) -> Result<NaiveDate, Failure> {
        let (start, end) = match self.period {
            Period::Week => {
                let start = day
                    .checked_sub_days(Days::new(u64::from(day.weekday().num_days_from_monday())))
                    .ok_or(Failure::Unsupported)?;
                (
                    start,
                    start
                        .checked_add_days(Days::new(6))
                        .ok_or(Failure::Unsupported)?,
                )
            }
            Period::Month => {
                let start = day.with_day(1).ok_or(Failure::Unsupported)?;
                let end = day
                    .with_day(28)
                    .and_then(|d| d.checked_add_days(Days::new(4)))
                    .and_then(|d| d.with_day(1))
                    .and_then(|d| d.pred_opt())
                    .ok_or(Failure::Unsupported)?;
                (start, end)
            }
            _ => return Ok(day),
        };
        self.days
            .range(start..=end)
            .next_back()
            .map(|(d, _)| *d)
            .ok_or(Failure::MissingPeriod)
    }

    fn bounds(&self, stamp: i64, end_label: bool, next: Option<i64>) -> Result<Times, Failure> {
        let dt = self
            .zone
            .timestamp_opt(stamp, 0)
            .single()
            .ok_or(Failure::Unsupported)?
            .naive_local();
        if !(1..=9999).contains(&dt.year()) {
            return Err(Failure::Unsupported);
        }
        let day = dt.date();
        let minutes = match self.period {
            Period::Minutes(n) if self.us || n != 240 => Some(n),
            _ => None,
        };
        let open = if let (true, Some(n)) = (end_label, minutes) {
            let clock = if !self.us && dt.hour() >= 13 {
                (13, 0)
            } else {
                (9, 30)
            };
            let anchor = self.zoned(day.and_hms_opt(clock.0, clock.1, 0).unwrap())?;
            let width = n * 60;
            anchor + (stamp - 1 - anchor).div_euclid(width) * width
        } else {
            stamp
        };
        let close = || -> Result<(i64, bool), Failure> {
            let date = self.last_day(day)?;
            let clock = match (self.us, self.days.get(&date)) {
                (true, Some(DayKind::Morning)) => (13, 0),
                (false, Some(DayKind::Morning)) => (11, 30),
                (true, Some(DayKind::Whole)) => (16, 0),
                (false, Some(DayKind::Whole)) => (15, 0),
                _ => return Err(Failure::MissingDay(date)),
            };
            let end = date.and_hms_opt(clock.0, clock.1, 0).unwrap();
            let Some(n) = minutes else {
                return Ok((self.zoned(end)?, true));
            };
            if end_label {
                return Ok((stamp, false));
            }
            let mut end = end.min(
                dt.checked_add_signed(Duration::minutes(n))
                    .ok_or(Failure::Unsupported)?,
            );
            if !self.us && dt.hour() < 12 {
                end = end.min(day.and_hms_opt(11, 30, 0).unwrap());
            }
            Ok((self.zoned(end)?, true))
        };
        match close() {
            Ok((end, calculated)) => Ok((open, end, calculated)),
            Err(Failure::MissingDay(_) | Failure::MissingPeriod) if next.is_some() => {
                Ok((open, if end_label { stamp } else { next.unwrap() }, false))
            }
            Err(error) => Err(error),
        }
    }
}

/// ZoneInfo uses the earlier occurrence of a repeated local time and the
/// pre-transition offset when a wall time falls in a forward clock jump.
pub(super) fn wall_timestamp(zone: Tz, local: NaiveDateTime) -> Option<i64> {
    if let Some(dt) = zone.from_local_datetime(&local).earliest() {
        return Some(dt.timestamp());
    }
    let previous = local.checked_sub_days(Days::new(1))?;
    let offset = zone.from_local_datetime(&previous).single()?.offset().fix();
    Some(local.and_utc().timestamp() - i64::from(offset.local_minus_utc()))
}

pub(super) fn market_zone(us: bool) -> Tz {
    if us {
        New_York
    } else {
        Shanghai
    }
}

#[pyfunction]
pub fn session_fields(stamp: i64, us: bool) -> Option<(&'static str, String, String)> {
    let (session, day, trade_day) = session_parts(stamp, us)?;
    Some((session, day.to_string(), trade_day.to_string()))
}

fn session_name(us: bool, minute: u32) -> (&'static str, bool) {
    if !us {
        return ("regular", false);
    }
    match minute {
        0..240 => ("overnight", false),
        240..570 => ("pre", false),
        570..960 => ("regular", false),
        960..1200 => ("post", false),
        _ => ("overnight", true),
    }
}

#[pyfunction]
pub fn market_session_fields(
    py: Python<'_>,
    stamp: &Bound<'_, PyAny>,
    us: bool,
) -> PyResult<(&'static str, String, String)> {
    if let Some(result) = stamp
        .downcast_exact::<PyInt>()
        .ok()
        .and_then(|s| s.extract::<i64>().ok())
        .and_then(|t| session_fields(t, us))
    {
        return Ok(result);
    }
    let dates = py.import("datetime")?;
    let tz = py.import("zoneinfo")?.call_method1(
        "ZoneInfo",
        (if us {
            "America/New_York"
        } else {
            "Asia/Shanghai"
        },),
    )?;
    let dt = dates
        .getattr("datetime")?
        .call_method1("fromtimestamp", (stamp, tz))?;
    let day = dt.call_method0("date")?;
    let minute =
        dt.getattr("hour")?.extract::<u32>()? * 60 + dt.getattr("minute")?.extract::<u32>()?;
    let (name, tomorrow) = session_name(us, minute);
    let local = day.call_method0("isoformat")?.extract::<String>()?;
    let trade = if tomorrow {
        day.add(dates.call_method1("timedelta", (1,))?)?
            .call_method0("isoformat")?
            .extract()?
    } else {
        local.clone()
    };
    Ok((name, local, trade))
}

pub(crate) fn session_parts(stamp: i64, us: bool) -> Option<(&'static str, NaiveDate, NaiveDate)> {
    let dt = market_zone(us).timestamp_opt(stamp, 0).single()?;
    let day = dt.date_naive();
    if !(1..=9999).contains(&day.year()) {
        return None;
    }
    let minute = dt.hour() * 60 + dt.minute();
    let (name, tomorrow) = session_name(us, minute);
    let trade_day = if tomorrow { day.succ_opt()? } else { day };
    if trade_day.year() > 9999 {
        return None;
    }
    Some((name, day, trade_day))
}

#[pyfunction]
pub fn annotate_bars<'py>(
    py: Python<'py>,
    bars: &Bound<'py, PyList>,
    us: bool,
    period: &str,
    days: &Bound<'py, PyDict>,
    now: f64,
) -> PyResult<Option<Bound<'py, PyList>>> {
    let Some(period) = Period::parse(period) else {
        return Ok(None);
    };
    let mut stamps = Vec::with_capacity(bars.len());
    let mut rows = Vec::with_capacity(bars.len());
    for bar in bars.iter() {
        let Ok(row) = bar.downcast_exact::<PyDict>() else {
            return Ok(None);
        };
        let Some(t) = row.get_item(pyo3::intern!(py, "time"))? else {
            return Ok(None);
        };
        if !t.is_exact_instance_of::<PyInt>() {
            return Ok(None);
        }
        let Ok(stamp) = t.extract::<i64>() else {
            return Ok(None);
        };
        let end = match row.get_item(pyo3::intern!(py, "bar_label"))? {
            None => false,
            Some(v) => {
                let Ok(s) = v.downcast_exact::<PyString>() else {
                    return Ok(None);
                };
                s.to_cow()? == "end"
            }
        };
        stamps.push((stamp, end));
        rows.push(row.copy()?);
    }
    let mut dates = BTreeMap::new();
    for (date, kind) in days.iter() {
        let (Ok(date), Ok(kind)) = (
            date.downcast_exact::<PyString>(),
            kind.downcast_exact::<PyString>(),
        ) else {
            return Ok(None);
        };
        let key = date.to_cow()?;
        let Some(date) = canonical_day(&key) else {
            return Ok(None);
        };
        dates.insert(
            date,
            match kind.to_cow()?.as_ref() {
                "MORNING" => DayKind::Morning,
                "WHOLE" | "AFTERNOON" => DayKind::Whole,
                _ => DayKind::Closed,
            },
        );
    }
    let result = py.allow_threads(|| {
        let session = Session {
            zone: market_zone(us),
            us,
            period,
            days: &dates,
        };
        stamps
            .iter()
            .enumerate()
            .map(|(i, &(t, end))| session.bounds(t, end, stamps.get(i + 1).map(|p| p.0)))
            .collect::<Result<Vec<_>, _>>()
    });
    let bounds = match result {
        Ok(v) => v,
        Err(Failure::Unsupported) => return Ok(None),
        Err(Failure::MissingPeriod) => return Err(PyValueError::new_err("周期交易日历缺失")),
        Err(Failure::MissingDay(d)) => {
            return Err(PyValueError::new_err(format!(
                "交易日历缺失或非交易日：{d}"
            )))
        }
    };
    let out = PyList::empty(py);
    for (row, (open, close, calculated)) in rows.into_iter().zip(bounds) {
        row.set_item(pyo3::intern!(py, "open_time"), open)?;
        if calculated {
            row.set_item(pyo3::intern!(py, "close_time"), close as f64)?;
        } else {
            row.set_item(pyo3::intern!(py, "close_time"), close)?;
        }
        row.set_item(pyo3::intern!(py, "confirmed"), close as f64 <= now)?;
        out.append(row)?;
    }
    Ok(Some(out))
}
