//! Regular-session calendar inputs including noncanonical ISO spellings and historical records.
use crate::calendar::annotate_bars;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyString},
};

struct Clock<'py> {
    py: Python<'py>,
    dates: Bound<'py, PyAny>,
    zone: Bound<'py, PyAny>,
    us: bool,
}
impl<'py> Clock<'py> {
    fn new(py: Python<'py>, symbol: &Bound<'py, PyAny>) -> PyResult<Self> {
        let us = symbol.call_method1("startswith", ("US.",))?.is_truthy()?;
        let zone = py.import("zoneinfo")?.call_method1(
            "ZoneInfo",
            (if us {
                "America/New_York"
            } else {
                "Asia/Shanghai"
            },),
        )?;
        Ok(Self {
            py,
            dates: py.import("datetime")?.into_any(),
            zone,
            us,
        })
    }
    fn instant(&self, t: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        self.dates
            .getattr("datetime")?
            .call_method1("fromtimestamp", (t, &self.zone))
    }
    fn delta(&self, days: i64) -> PyResult<Bound<'py, PyAny>> {
        self.dates.call_method1("timedelta", (days,))
    }
    fn replace_day(&self, day: &Bound<'py, PyAny>, d: i32) -> PyResult<Bound<'py, PyAny>> {
        let kw = PyDict::new(self.py);
        kw.set_item("day", d)?;
        day.call_method("replace", (), Some(&kw))
    }
    fn at(
        &self,
        dt: &Bound<'py, PyAny>,
        h: i32,
        m: i32,
        clear_micro: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let kw = PyDict::new(self.py);
        kw.set_item("hour", h)?;
        kw.set_item("minute", m)?;
        kw.set_item("second", 0)?;
        if clear_micro {
            kw.set_item("microsecond", 0)?
        }
        dt.call_method("replace", (), Some(&kw))
    }
    fn width(&self, period: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let built = self.py.import("builtins")?;
        built.call_method1(
            "int",
            (period.get_item(built.call_method1("slice", (self.py.None(), -1))?)?,),
        )
    }
    fn last_day(
        &self,
        day: &Bound<'py, PyAny>,
        period: &Bound<'py, PyAny>,
        days: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let (start, end) = if period.eq("1w")? {
            let weekday = day.call_method0("weekday")?.extract::<i64>()?;
            (
                day.sub(self.delta(weekday)?)?,
                day.add(self.delta(6 - weekday)?)?,
            )
        } else {
            let next = self.replace_day(day, 28)?.add(self.delta(4)?)?;
            (
                self.replace_day(day, 1)?,
                self.replace_day(&next, 1)?.sub(self.delta(1)?)?,
            )
        };
        let start = start.str()?;
        let end = end.str()?;
        let candidates = PyList::empty(self.py);
        for item in days.try_iter()? {
            let key = item?;
            if start.as_any().le(&key)? && key.le(&end)? {
                candidates.append(key)?
            }
        }
        candidates.call_method0("sort")?;
        if candidates.is_empty() {
            return Err(PyValueError::new_err("周期交易日历缺失"));
        }
        self.dates
            .getattr("datetime")?
            .call_method1(
                "fromisoformat",
                (candidates.get_item(candidates.len() - 1)?,),
            )?
            .call_method0("date")
    }
    fn close(
        &self,
        stamp: &Bound<'py, PyAny>,
        dt: &Bound<'py, PyAny>,
        period: &Bound<'py, PyAny>,
        days: &Bound<'py, PyAny>,
        label: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let mut day = dt.call_method0("date")?;
        let grouped = period.eq("1w")? || period.eq("1mo")?;
        if grouped {
            day = self.last_day(&day, period, days)?
        }
        let kind = days.call_method1("get", (day.str()?,))?;
        let short = kind.eq("MORNING")?;
        if !short && !kind.eq("WHOLE")? && !kind.eq("AFTERNOON")? {
            return Err(PyValueError::new_err(format!(
                "交易日历缺失或非交易日：{}",
                day.str()?
            )));
        }
        let (h, m) = match (self.us, short) {
            (true, true) => (13, 0),
            (true, false) => (16, 0),
            (false, true) => (11, 30),
            (false, false) => (15, 0),
        };
        let clock = self.dates.call_method1("time", (h, m))?;
        let mut end = self
            .dates
            .getattr("datetime")?
            .call_method1("combine", (day, clock, &self.zone))?;
        if grouped || period.eq("1d")? || (!self.us && period.eq("240m")?) {
            return end.call_method0("timestamp");
        }
        if label.eq("end")? {
            return Ok(stamp.clone());
        }
        let kw = PyDict::new(self.py);
        kw.set_item("minutes", self.width(period)?)?;
        let candidate = dt.add(self.dates.call_method("timedelta", (), Some(&kw))?)?;
        if candidate.lt(&end)? {
            end = candidate
        }
        if !self.us && dt.getattr("hour")?.lt(12)? {
            let lunch = self.at(dt, 11, 30, false)?;
            if lunch.lt(&end)? {
                end = lunch
            }
        }
        end.call_method0("timestamp")
    }
}
#[pyfunction]
pub fn market_close_time<'py>(
    py: Python<'py>,
    stamp: &Bound<'py, PyAny>,
    symbol: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    days: &Bound<'py, PyAny>,
    label: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let clock = Clock::new(py, symbol)?;
    clock.close(stamp, &clock.instant(stamp)?, period, days, label)
}
#[pyfunction]
pub fn market_annotate<'py>(
    py: Python<'py>,
    bars: &Bound<'py, PyAny>,
    symbol: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    days: &Bound<'py, PyAny>,
    now: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    if !bars.is_truthy()? {
        return Ok(PyList::empty(py));
    }
    let us = symbol.call_method1("startswith", ("US.",))?.is_truthy()?;
    if let (Ok(rows), Ok(dates), Ok(period)) = (
        bars.downcast_exact::<PyList>(),
        days.downcast_exact::<PyDict>(),
        period.downcast_exact::<PyString>(),
    ) {
        if now.is_exact_instance_of::<PyFloat>() || now.is_exact_instance_of::<PyInt>() {
            if let Ok(n) = now.extract::<f64>() {
                if let Some(result) =
                    annotate_bars(py, rows, us, &period.extract::<String>()?, dates, n)?
                {
                    return Ok(result);
                }
            }
        }
    }
    let clock = Clock::new(py, symbol)?;
    let out = PyList::empty(py);
    for (i, row) in bars.try_iter()?.enumerate() {
        let row = row?;
        let stamp = row.get_item("time")?;
        let label = row.call_method1("get", ("bar_label", "start"))?;
        let mut open = stamp.clone();
        let mut dt = None;
        if label.eq("end")?
            && period.call_method1("endswith", ("m",))?.is_truthy()?
            && (clock.us || period.ne("240m")?)
        {
            let local = clock.instant(&stamp)?;
            let afternoon = !clock.us && local.getattr("hour")?.ge(13)?;
            let anchor = clock
                .at(
                    &local,
                    if afternoon { 13 } else { 9 },
                    if afternoon { 0 } else { 30 },
                    true,
                )?
                .call_method0("timestamp")?;
            let anchor = py.import("builtins")?.call_method1("int", (anchor,))?;
            let width = clock.width(period)?.mul(60)?;
            open = anchor.add(stamp.sub(1)?.sub(&anchor)?.floor_div(&width)?.mul(width)?)?;
            dt = Some(local);
        }
        let end = match dt
            .map_or_else(|| clock.instant(&stamp), Ok)
            .and_then(|dt| clock.close(&stamp, &dt, period, days, &label))
        {
            Err(e) if e.is_instance_of::<PyValueError>(py) && i + 1 != bars.len()? => {
                if label.eq("end")? {
                    stamp
                } else {
                    bars.get_item(i + 1)?.get_item("time")?
                }
            }
            other => other?,
        };
        let result = PyDict::new(py);
        result.call_method1("update", (row,))?;
        result.set_item("open_time", open)?;
        result.set_item("close_time", &end)?;
        result.set_item("confirmed", end.le(now)?)?;
        out.append(result)?;
    }
    Ok(out)
}

#[pyfunction]
pub fn market_expected_day<'py>(
    py: Python<'py>,
    symbol: &Bound<'py, PyAny>,
    days: &Bound<'py, PyAny>,
    now: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let clock = Clock::new(py, symbol)?;
    let kw = PyDict::new(py);
    kw.set_item("tzinfo", &clock.zone)?;
    let period = PyString::new(py, "1d");
    let label = PyString::new(py, "start");
    let mut latest: Option<Bound<'py, PyAny>> = None;
    for day in days.try_iter()? {
        let day = day?;
        let dt = clock
            .dates
            .getattr("datetime")?
            .call_method1("fromisoformat", (&day,))?
            .call_method("replace", (), Some(&kw))?;
        let stamp = dt.call_method0("timestamp")?;
        let end = clock.close(&stamp, &clock.instant(&stamp)?, &period, days, &label)?;
        if end.add(120)?.le(now)?
            && match &latest {
                None => true,
                Some(old) => day.gt(old)?,
            }
        {
            latest = Some(day)
        }
    }
    Ok(latest)
}

#[pyfunction]
pub fn market_latest_intraday<'py>(
    py: Python<'py>,
    symbol: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    days: &Bound<'py, PyAny>,
    now: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let clock = Clock::new(py, symbol)?;
    let dt = clock.instant(now)?;
    if !days.contains(dt.call_method0("date")?.str()?)? {
        return Ok(None);
    }
    let mut opening = clock.at(&dt, 9, 30, true)?;
    let end = clock.instant(&clock.close(
        now,
        &dt,
        &PyString::new(py, "1d"),
        days,
        &PyString::new(py, "start"),
    )?)?;
    if dt.ge(&end)? {
        return Ok(Some(end.call_method0("timestamp")?));
    }
    let mut cutoff = dt.clone();
    if !clock.us {
        if dt.getattr("hour")?.ge(13)? {
            opening = clock.at(&opening, 13, 0, true)?
        } else {
            let noon = clock.at(&dt, 11, 30, true)?;
            if noon.lt(&cutoff)? {
                cutoff = noon
            }
        }
    }
    if cutoff.lt(&opening)? {
        return Ok(None);
    }
    let width = clock.width(period)?.mul(60)?;
    let intervals = py.import("builtins")?.call_method1(
        "int",
        (cutoff
            .sub(&opening)?
            .call_method0("total_seconds")?
            .floor_div(&width)?,),
    )?;
    if !intervals.is_truthy()? {
        return if !clock.us && opening.getattr("hour")?.eq(13)? {
            Ok(Some(
                clock
                    .at(&opening, 11, 30, true)?
                    .call_method0("timestamp")?,
            ))
        } else {
            Ok(None)
        };
    }
    Ok(Some(
        opening
            .call_method0("timestamp")?
            .add(intervals.mul(width)?)?,
    ))
}
