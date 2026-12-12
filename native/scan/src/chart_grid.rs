//! Adapt exchange calendars and legacy date formats to the Rust grid.
use crate::{market_routes::attr, settings::http_error};
use chrono::{Datelike, Duration, NaiveDate};
use nas_market_storage::chart_grid::{project, spans};
use pyo3::{
    prelude::*,
    types::{PyDict, PyString},
};
use std::collections::BTreeMap;

#[pyfunction]
pub fn chart_grid(
    days: &Bound<'_, PyDict>,
    market: &str,
    period: &str,
    mode: &str,
    label: &str,
    anchor: &str,
) -> Option<Vec<i64>> {
    let mut calendar = BTreeMap::new();
    for (key, value) in days.iter() {
        let iso = key.extract::<String>().ok()?;
        let day = NaiveDate::parse_from_str(&iso, "%Y-%m-%d").ok()?;
        // Python accepts additional ISO spellings and sorts original keys lexically.
        if day.to_string() != iso || !(1970..2102).contains(&day.year()) {
            return None;
        }
        calendar.insert(day, value.extract::<String>().ok()?);
    }
    project(&calendar, market, period, mode, label, anchor)
}

fn date_group<'py>(
    day: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = day.py();
    if period.eq("1w")? {
        return day
            .call_method0("isocalendar")?
            .get_item(py.import("builtins")?.call_method1("slice", (2,))?);
    }
    if period.eq("1mo")? {
        return Ok((day.getattr("year")?, day.getattr("month")?)
            .into_pyobject(py)?
            .into_any());
    }
    Ok(day.clone())
}
#[pyfunction]
pub fn market_chart_grid<'py>(
    py: Python<'py>,
    days: &Bound<'py, PyAny>,
    market: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    mode: &Bound<'py, PyAny>,
    label: &Bound<'py, PyAny>,
    anchor: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, pyo3::types::PyList>> {
    let date = py.import("datetime")?;
    let date_type = date.getattr("date")?;
    let string = |v: &Bound<'_, PyAny>| {
        v.downcast_exact::<pyo3::types::PyString>()
            .ok()?
            .extract::<String>()
            .ok()
    };
    if let (Ok(calendar), Some(m), Some(p), Some(mode), Some(label)) = (
        days.downcast_exact::<PyDict>(),
        string(market),
        string(period),
        string(mode),
        string(label),
    ) {
        if anchor.get_type().is(&date_type) {
            if let Some(slots) = chart_grid(
                calendar,
                &m,
                &p,
                &mode,
                &label,
                &anchor.call_method0("isoformat")?.extract::<String>()?,
            ) {
                return pyo3::types::PyList::new(py, slots);
            }
        }
    }
    let built = py.import("builtins")?;
    let zone = py.import("zoneinfo")?.call_method1(
        "ZoneInfo",
        (if market.eq("US")? {
            "America/New_York"
        } else {
            "Asia/Shanghai"
        },),
    )?;
    let intraday = period.call_method1("endswith", ("m",))?.is_truthy()?
        && !(market.eq("CN")? && period.eq("240m")?);
    let times = pyo3::types::PyList::empty(py);
    let mut last = py.None().into_bound(py);
    let midnight = date.getattr("time")?.getattr("min")?;
    for entry in built
        .call_method1("sorted", (days.call_method0("items")?,))?
        .try_iter()?
    {
        let pair = entry?;
        let day = date_type.call_method1("fromisoformat", (pair.get_item(0)?,))?;
        let kind = pair.get_item(1)?;
        if day.lt(anchor)? || !(kind.eq("WHOLE")? || kind.eq("MORNING")? || kind.eq("AFTERNOON")?) {
            continue;
        }
        let combine = || {
            date.getattr("datetime")?
                .call_method1("combine", (&day, &midnight, &zone))
        };
        if !intraday {
            let group = date_group(&day, period)?;
            if group.ne(date_group(anchor, period)?)? && group.ne(&last)? {
                times
                    .append(built.call_method1("int", (combine()?.call_method0("timestamp")?,))?)?;
            }
            last = group;
            continue;
        }
        let start = combine()?;
        let cn = market.eq("CN")?;
        let sessions = spans(
            cn,
            kind.eq("MORNING")?,
            kind.eq("AFTERNOON")?,
            !cn && mode.eq("all")?,
            !cn && mode.eq("extended")?,
        );
        let slice = built.call_method1("slice", (py.None(), -1))?;
        let width = built
            .call_method1("int", (period.get_item(slice)?,))?
            .mul(60)?;
        for (opening, closing) in sessions {
            let stamp = |minute: i64| -> PyResult<Bound<'py, PyAny>> {
                let offset = date.call_method1("timedelta", (0, minute * 60))?;
                built.call_method1("int", (start.add(offset)?.call_method0("timestamp")?,))
            };
            let start = stamp(opening)?;
            let stop = stamp(closing)?;
            for t in built
                .call_method1("range", (start, &stop, &width))?
                .try_iter()?
            {
                let t = t?;
                if label.eq("end")? {
                    let end = t.add(&width)?;
                    times.append(if end.gt(&stop)? { &stop } else { &end })?;
                } else {
                    times.append(t)?
                }
            }
        }
        if times.len() >= 2400 {
            break;
        }
    }
    Ok(times)
}

type Obj<'py> = Bound<'py, PyAny>;

/// Calendar pages start at the first of the month to share provider cache entries.
/// Some calendars publish only through December, so bound a second attempt to that year.
#[pyclass(frozen)]
pub struct GridRequest {
    symbol: String,
    market: &'static str,
    period: String,
    mode: String,
    label: String,
    anchor: NaiveDate,
    first: NaiveDate,
    end: NaiveDate,
    ranged: bool,
    reader: Py<PyAny>,
}

fn as_date(py: Python<'_>, day: NaiveDate) -> PyResult<Obj<'_>> {
    py.import("datetime")?
        .call_method1("date", (day.year(), day.month(), day.day()))
}

#[pymethods]
impl GridRequest {
    #[new]
    #[allow(clippy::too_many_arguments)]
    fn new(
        symbol: String,
        period: String,
        mode: String,
        day: &Obj<'_>,
        label: String,
        radar: &Obj<'_>,
        external: &Obj<'_>,
        select: &Obj<'_>,
    ) -> PyResult<Self> {
        let invalid = || http_error(day.py(), 422, Some("图表时间轴参数无效"));
        let anchor = NaiveDate::parse_from_str(
            &day.call_method0("isoformat")?.extract::<String>()?,
            "%Y-%m-%d",
        )
        .map_err(|_| invalid())?;
        if !nas_market_storage::scan_scope::radar_symbol(&symbol, true)
            || !matches!(
                period.as_str(),
                "1m" | "5m" | "15m" | "30m" | "60m" | "120m" | "240m" | "1d" | "1w" | "1mo"
            )
            || !matches!(mode.as_str(), "regular" | "extended" | "all")
            || !matches!(label.as_str(), "start" | "end" | "date")
            || !(1970..2100).contains(&anchor.year())
        {
            return Err(invalid());
        }
        let market = if symbol.starts_with("US.") {
            "US"
        } else {
            "CN"
        };
        let first = anchor.with_day(1).ok_or_else(invalid)?;
        let horizon = if matches!(period.as_str(), "1d" | "1w" | "1mo" | "240m") {
            365
        } else {
            90
        };
        let end = first + Duration::days(horizon);
        let provider = if external.is_none() {
            radar.clone()
        } else {
            select
                .call1((external, &symbol, "trading_days"))?
                .getattr("provider")?
        };
        let (reader, ranged) = match attr(&provider, "trading_days_between")? {
            Some(method) if method.is_truthy()? => (method, true),
            _ => (radar.getattr("trading_days")?, false),
        };
        Ok(Self {
            symbol,
            market,
            period,
            mode,
            label,
            anchor,
            first,
            end,
            ranged,
            reader: reader.unbind(),
        })
    }

    fn request<'py>(&self, invoke: &Obj<'py>, retry: bool) -> PyResult<Option<Obj<'py>>> {
        let py = invoke.py();
        let read = self.reader.bind(py);
        if !self.ranged {
            return if retry {
                Ok(None)
            } else {
                Ok(Some(invoke.call1((read, &self.symbol))?))
            };
        }
        let end = if retry {
            if self.end.year() == self.first.year() {
                return Ok(None);
            }
            NaiveDate::from_ymd_opt(self.first.year(), 12, 31).unwrap()
        } else {
            self.end
        };
        Ok(Some(invoke.call1((
            read,
            &self.symbol,
            as_date(py, self.first)?,
            as_date(py, end)?,
        ))?))
    }

    fn result<'py>(
        &self,
        days: &Obj<'py>,
        external: &Obj<'py>,
        select: &Obj<'py>,
        now: f64,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = days.py();
        let mut days = days.clone();
        if !self.ranged {
            let zone = crate::calendar::market_zone(self.market == "US");
            if let Some(local) = crate::monitor_clock::local(now, zone) {
                if self.anchor < local.date_naive() - Duration::days(100) {
                    days = PyDict::new(py).into_any();
                }
            }
        }
        let mut mode = self.mode.as_str();
        if mode == "all" && !external.is_none() {
            let history = select
                .call1((external, &self.symbol, "history"))?
                .getattr("provider")?;
            if let Some(flag) = attr(&history, "overnight")? {
                if flag.is(&false.into_pyobject(py)?) {
                    mode = "extended";
                }
            }
        }
        let times = market_chart_grid(
            py,
            &days,
            PyString::new(py, self.market).as_any(),
            PyString::new(py, &self.period).as_any(),
            PyString::new(py, mode).as_any(),
            PyString::new(py, &self.label).as_any(),
            &as_date(py, self.anchor)?,
        )?;
        let response = PyDict::new(py);
        response.set_item("times", times)?;
        Ok(response)
    }
}
