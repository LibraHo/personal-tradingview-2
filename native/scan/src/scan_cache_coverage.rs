//! Evidence required to reuse cached history at a particular exchange close.
use crate::{
    calendar::market_zone,
    extended_session::{extended_bars, us_segments},
    monitor_clock::{local, stamp},
};
use chrono::Timelike;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList},
};

fn confirmed_at<'py>(bars: &Bound<'py, PyList>, close: f64) -> PyResult<Option<Bound<'py, PyAny>>> {
    for i in (0..bars.len()).rev() {
        let bar = bars.get_item(i)?;
        if bar.get_item("confirmed")?.is_truthy()? && bar.get_item("close_time")?.eq(close)? {
            return Ok(Some(bar));
        }
    }
    Ok(None)
}

fn observed_at_close(bar: &Bound<'_, PyAny>) -> PyResult<bool> {
    let observed = bar.call_method1("get", ("observed_at", 0))?;
    Ok(!observed.lt(bar.get_item("close_time")?)?)
}

#[pyclass]
pub struct ScanCacheCoverage {
    required: Option<f64>,
    native_due: Option<f64>,
    half_day_start: Option<i64>,
    mode: String,
    calendar: Py<PyDict>,
}

#[pymethods]
impl ScanCacheCoverage {
    #[new]
    #[pyo3(signature=(days, symbol, period, mode, now, live, aggregate, required, native_due))]
    pub(crate) fn new(
        days: &Bound<'_, PyDict>,
        symbol: &str,
        period: &str,
        mode: &str,
        now: f64,
        live: bool,
        aggregate: bool,
        required: Option<f64>,
        native_due: Option<f64>,
    ) -> PyResult<Self> {
        let mut half_day_start = None;
        if live && !symbol.starts_with("US.") && period == "120m" {
            let zone = market_zone(false);
            let at =
                local(now, zone).ok_or_else(|| PyValueError::new_err("timestamp out of range"))?;
            let day = at.date_naive();
            if days.contains(day.to_string())? {
                let minute = at.hour() * 60 + at.minute();
                let start = match minute {
                    570..690 => Some(570),
                    780..900 => Some(780),
                    _ => None,
                };
                half_day_start = start.and_then(|m| stamp(day, m, zone));
            }
        }
        Ok(Self {
            required,
            half_day_start,
            mode: mode.to_owned(),
            calendar: days.clone().unbind(),
            native_due: native_due.filter(|v| aggregate && *v != 0.),
        })
    }

    pub(crate) fn current(
        &self,
        rows: &Bound<'_, PyList>,
        sources: &Bound<'_, PyDict>,
        check_observed: bool,
        clock: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        let Some(close) = self.required else {
            return Ok(false);
        };
        let Some(bar) = confirmed_at(rows, close)? else {
            return Ok(false);
        };
        if let Some(due) = self.native_due {
            let py = rows.py();
            let open = bar.get_item("open_time")?.extract::<f64>()?;
            // An hourly source bar closes at its timestamp (end labels), or between
            // its timestamp and one hour later (start labels, capped at session end).
            // Only these two intervals can contribute evidence for either close.
            let candidates = PyList::empty(py);
            for (key, _) in sources {
                let t = key.extract::<f64>()?;
                if (t <= close && t + 3600. > open) || (t <= due && t + 3600. >= due) {
                    candidates.append(key)?;
                }
            }
            candidates.call_method0("sort")?;
            let raw = PyList::empty(py);
            for key in candidates {
                raw.append(sources.as_any().get_item(key)?)?;
            }
            let spans = us_segments(py, self.calendar.bind(py), &self.mode)?;
            let hours = extended_bars(py, raw.as_any(), "60m", &spans, &clock.call0()?, false)?;
            let Some(latest) = confirmed_at(&hours, due)? else {
                return Ok(false);
            };
            if confirmed_at(&hours, close)?.is_none() {
                return Ok(false);
            }
            if check_observed {
                for part in hours {
                    let end = part.get_item("close_time")?.extract::<f64>()?;
                    if open < end && end <= close && !observed_at_close(&part)? {
                        return Ok(false);
                    }
                }
                if !observed_at_close(&latest)? {
                    return Ok(false);
                }
            }
        } else if check_observed && !observed_at_close(&bar)? {
            return Ok(false);
        }
        if let Some(start) = self.half_day_start {
            return Ok(!rows
                .get_item(rows.len() - 1)?
                .get_item("open_time")?
                .lt(start)?);
        }
        Ok(true)
    }
}
