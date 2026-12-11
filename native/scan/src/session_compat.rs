//! OS zoneinfo and Python's civil-time operations cover operator-supplied zones,
//! historical aliases and unnormalised stored schedules outside the chrono fast path.
use crate::monitor_clock::segments;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PySet, PySlice},
};

type Window = (f64, f64, &'static str, String, f64, Option<f64>);

struct Clock<'py> {
    datetime: Bound<'py, PyAny>,
    delta: Bound<'py, PyAny>,
    midnight: Bound<'py, PyAny>,
    zone: Bound<'py, PyAny>,
}
impl<'py> Clock<'py> {
    fn new(py: Python<'py>) -> PyResult<Self> {
        let module = py.import("datetime")?;
        Ok(Self {
            datetime: module.getattr("datetime")?,
            delta: module.getattr("timedelta")?,
            midnight: module.getattr("time")?.getattr("min")?,
            zone: py.import("zoneinfo")?.getattr("ZoneInfo")?,
        })
    }
    fn add(
        &self,
        date: &Bound<'py, PyAny>,
        days: i64,
        minutes: i64,
    ) -> PyResult<Bound<'py, PyAny>> {
        let delta = self.delta.call1((days, 0, 0, 0, minutes))?;
        date.add(delta)
    }
    fn midnight(
        &self,
        day: &Bound<'py, PyAny>,
        zone: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.datetime
            .call_method1("combine", (day, &self.midnight, zone))
    }
}
fn timestamp(date: &Bound<'_, PyAny>) -> PyResult<f64> {
    date.call_method0("timestamp")?.extract()
}

#[pyfunction]
pub fn monitor_minute(value: &Bound<'_, PyAny>) -> PyResult<i64> {
    let parts = value.call_method1("split", (":",))?;
    let n = parts.len()?;
    if n != 2 {
        return Err(PyValueError::new_err(if n < 2 {
            format!("not enough values to unpack (expected 2, got {n})")
        } else {
            "too many values to unpack (expected 2)".into()
        }));
    }
    let int = value.py().import("builtins")?.getattr("int")?;
    int.call1((parts.get_item(0)?,))?
        .mul(60)?
        .add(int.call1((parts.get_item(1)?,))?)?
        .extract()
}
fn custom<'py>(
    monitor: &Bound<'py, PyAny>,
    market: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let windows = monitor.call_method1("get", ("session_windows",))?;
    if !windows.is_truthy()? {
        return Ok(None);
    }
    let selected = windows.call_method1("get", (market,))?;
    Ok(selected.is_truthy()?.then_some(selected))
}
fn bounds(item: &Bound<'_, PyAny>) -> PyResult<(i64, i64)> {
    Ok((
        monitor_minute(&item.get_item("start")?)?,
        monitor_minute(&item.get_item("end")?)?,
    ))
}
fn defaults(us: bool) -> Vec<(i64, i64)> {
    if us {
        vec![(570, 960)]
    } else {
        vec![(570, 690), (780, 900)]
    }
}

#[pyfunction]
pub fn monitor_segments(
    market: &Bound<'_, PyAny>,
    kind: &Bound<'_, PyAny>,
) -> PyResult<Vec<(i64, i64, &'static str)>> {
    Ok(segments(
        !market.eq("CN")?,
        kind.extract::<String>().as_deref().unwrap_or(""),
    ))
}

#[pyfunction]
pub fn monitor_os_windows(
    monitor: &Bound<'_, PyAny>,
    market: &Bound<'_, PyAny>,
    now: f64,
    kind: &Bound<'_, PyAny>,
    previous_close: bool,
    close_slot: bool,
    select: bool,
    zones: &Bound<'_, PyAny>,
) -> PyResult<Vec<Window>> {
    let py = monitor.py();
    let clock = Clock::new(py)?;
    let zone = zones.get_item(market)?;
    let us = market.eq("US")?;
    let at = clock.datetime.call_method1(
        "fromtimestamp",
        (if previous_close { now - 60. } else { now }, &zone),
    )?;
    let trade = clock.add(
        &at.call_method0("date")?,
        i64::from(us && at.getattr("hour")?.ge(20)?),
        0,
    )?;
    let sessions = segments(us, kind.extract::<String>().as_deref().unwrap_or(""));
    if trade.call_method0("weekday")?.ge(5)? || sessions.is_empty() {
        return Ok(Vec::new());
    }
    let midnight = clock.midnight(&trade, &zone)?;
    let selected = custom(monitor, market)?;
    let mut ranges = Vec::new();
    let local = match selected {
        Some(items) => {
            let name = items
                .get_item(0)?
                .call_method1("get", ("timezone", zone.getattr("key")?))?;
            let tz = clock.zone.call1((name,))?;
            for item in items.try_iter()? {
                let item = item?;
                let (a, b) = bounds(&item)?;
                ranges.push((a, b, item.call_method1("get", ("basis",))?.eq("close")?));
            }
            tz
        }
        None => {
            ranges.extend(defaults(us).into_iter().map(|(a, b)| (a, b, false)));
            zone.clone()
        }
    };
    let regular_end = sessions
        .iter()
        .filter(|seg| seg.2 == "regular")
        .map(|seg| seg.1)
        .max()
        .expect("valid session");
    let wall = |m| clock.add(&midnight, 0, m);
    let regular_close = timestamp(&wall(regular_end)?)?;
    let local_date = |minute| {
        wall(minute)?
            .call_method1("astimezone", (&local,))?
            .call_method0("date")
    };
    let first = local_date(sessions[0].0)?;
    let last = local_date(sessions.last().unwrap().1)?;
    let difference: i64 = last.sub(&first)?.getattr("days")?.extract()?;
    let starts = (-1..=difference)
        .map(|offset| clock.midnight(&clock.add(&first, offset, 0)?, &local))
        .collect::<PyResult<Vec<_>>>()?;
    let segments = sessions
        .into_iter()
        .map(|(a, b, mode)| Ok((timestamp(&wall(a)?)?, timestamp(&wall(b)?)?, mode)))
        .collect::<PyResult<Vec<_>>>()?;
    let trade_day: String = trade.call_method0("isoformat")?.extract()?;
    let mut windows = Vec::new();
    let mut append = |a, b, mode, close| windows.push((a, b, mode, trade_day.clone(), b, close));
    for (a, b, review) in ranges {
        if review {
            append(
                timestamp(&wall(a.max(regular_end))?)?,
                timestamp(&wall(b)?)?,
                "regular",
                Some(regular_close),
            );
            continue;
        }
        for start in &starts {
            let t0 = timestamp(&clock.add(start, 0, a)?)?;
            let t1 = timestamp(&clock.add(start, i64::from(b < a), b)?)?;
            for &(opening, closing, mode) in &segments {
                if us && local.eq(&zone)? && mode != "regular" && (a, b) == (570, 960) {
                    continue;
                }
                let from = t0.max(opening);
                let to = t1.min(closing);
                if from < to {
                    append(
                        from,
                        to,
                        mode,
                        (mode == "extended" && opening == regular_close).then_some(regular_close),
                    );
                }
            }
        }
    }
    if !select {
        return Ok(windows);
    }
    if close_slot {
        if let Some(w) = windows.iter().find(|w| w.1 <= now && now < w.1 + 60.) {
            let mut finished = w.clone();
            finished.4 = w.1 + 60.;
            return Ok(vec![finished]);
        }
    }
    Ok(windows
        .into_iter()
        .find(|w| w.0 <= now && now < w.1)
        .into_iter()
        .collect())
}

#[pyfunction]
pub fn monitor_os_fixed(
    monitor: &Bound<'_, PyAny>,
    market: &Bound<'_, PyAny>,
    now: f64,
    kind: &Bound<'_, PyAny>,
    zones: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    let schedule = monitor.call_method1("get", ("schedule",))?;
    if !schedule.is_truthy()? {
        return Ok(false);
    }
    let py = monitor.py();
    let clock = Clock::new(py)?;
    let tz = schedule.get_item("timezone")?;
    let at = clock
        .datetime
        .call_method1("fromtimestamp", (now, clock.zone.call1((&tz,))?))?;
    if !schedule
        .get_item("weekdays")?
        .contains(at.call_method0("weekday")?)?
    {
        return Ok(false);
    }
    let values = py
        .get_type::<PySet>()
        .call1((schedule.get_item("times")?,))?;
    let zone = zones.get_item(market)?.getattr("key")?;
    if tz.eq(&zone)? {
        let us = market.eq("US")?;
        let (close, legacy, half) = if us {
            ("16:00", "16:05", "13:00")
        } else {
            ("15:00", "15:05", "11:30")
        };
        if !monitor.contains("session_windows")? && values.contains(legacy)? {
            values.call_method1("remove", (legacy,))?;
            values.call_method1("add", (close,))?;
        }
        let regular = match custom(monitor, market)? {
            None => true,
            Some(items)
                if items
                    .get_item(0)?
                    .call_method1("get", ("timezone", &zone))?
                    .eq(&zone)? =>
            {
                let mut ranges = items
                    .try_iter()?
                    .map(|v| bounds(&v?))
                    .collect::<PyResult<Vec<_>>>()?;
                ranges.sort_unstable();
                ranges == defaults(us)
            }
            Some(_) => false,
        };
        if kind.eq("MORNING")? && regular && values.contains(close)? {
            values.call_method1("remove", (close,))?;
            values.call_method1("add", (half,))?;
        }
    }
    values.contains(at.call_method1("strftime", ("%H:%M",))?)
}

#[pyfunction]
pub fn monitor_os_slot(
    schedule: &Bound<'_, PyAny>,
    now: f64,
    upcoming: bool,
) -> PyResult<Option<f64>> {
    let py = schedule.py();
    let clock = Clock::new(py)?;
    let tz = clock.zone.call1((schedule.get_item("timezone")?,))?;
    let at = clock.datetime.call_method1("fromtimestamp", (now, tz))?;
    let int = py.import("builtins")?.getattr("int")?;
    let hour = PySlice::new(py, 0, 2, 1);
    let minute = PySlice::new(py, 3, isize::MAX, 1);
    for offset in 0..if upcoming { 8 } else { 1 } {
        let day = clock.add(&at, offset, 0)?;
        if !schedule
            .get_item("weekdays")?
            .contains(day.call_method0("weekday")?)?
        {
            continue;
        }
        let mut result: Option<f64> = None;
        for item in schedule.get_item("times")?.try_iter()? {
            let item = item?;
            let fields = PyDict::new(py);
            fields.set_item("hour", int.call1((item.get_item(&hour)?,))?)?;
            fields.set_item("minute", int.call1((item.get_item(&minute)?,))?)?;
            fields.set_item("second", 0)?;
            fields.set_item("microsecond", 0)?;
            let slot = timestamp(&day.call_method("replace", (), Some(&fields))?)?;
            if (upcoming && slot > now) || (!upcoming && slot <= now) {
                result = Some(result.map_or(slot, |old| {
                    if upcoming {
                        old.min(slot)
                    } else {
                        old.max(slot)
                    }
                }));
            }
        }
        if result.is_some() {
            return Ok(result);
        }
    }
    Ok(None)
}

#[pyfunction]
pub fn monitor_symbol_market(code: &Bound<'_, PyAny>) -> PyResult<&'static str> {
    Ok(if code.call_method1("startswith", ("US.",))?.is_truthy()? {
        "US"
    } else {
        "CN"
    })
}

#[pyfunction]
pub fn monitor_scope_markets<'py>(
    scope: &Bound<'py, PyAny>,
    zones: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    use pyo3::types::PyList;
    let py = scope.py();
    let market = scope.call_method1("get", ("market",))?;
    if zones.contains(&market)? {
        return Ok(PyList::new(py, [market])?.into_any());
    }
    let kind = scope.call_method1("get", ("kind",))?;
    let sorted = py.import("builtins")?.getattr("sorted")?;
    let chosen = PySet::empty(py)?;
    if kind.eq("symbols")? || kind.eq("members")? {
        let symbols = scope.call_method1("get", ("symbols",))?;
        if symbols.is_truthy()? {
            for code in symbols.try_iter()? {
                chosen.add(monitor_symbol_market(&code?)?)?;
            }
            return sorted.call1((chosen,));
        }
    }
    if kind.eq("groups")? {
        let groups = scope.call_method1("get", ("groups",))?;
        if groups.is_truthy()? {
            for group in groups.try_iter()? {
                chosen.add(group?.call_method1("partition", (":",))?.get_item(0)?)?;
            }
            if chosen.as_any().le(zones.call_method0("keys")?)? {
                return sorted.call1((chosen,));
            }
        }
    }
    py.get_type::<PyList>().call1((zones,))
}
