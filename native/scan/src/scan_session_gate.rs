//! Resolve an exchange session using the scheduler's clock and feed-specific day calendar.
//! The browser's status projection only reads the cache; the worker can refresh it between probes.
use crate::{calendar::market_zone, monitor_clock::local};
use chrono::Timelike;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyTuple},
};
const KINDS: [&str; 3] = ["WHOLE", "MORNING", "AFTERNOON"];

#[pyclass]
pub struct ScanSessionGate {
    monitor: Py<PyAny>,
    market: String,
    at: f64,
    fixed: bool,
    current: f64,
    boundary: bool,
    active: Py<PyAny>,
    fixed_now: Py<PyAny>,
}
#[pymethods]
impl ScanSessionGate {
    #[new]
    fn new(
        monitor: &Bound<'_, PyAny>,
        market: &str,
        at: f64,
        fixed: bool,
        current: f64,
        active: Py<PyAny>,
        fixed_now: Py<PyAny>,
    ) -> PyResult<Self> {
        let local = local(at, market_zone(market == "US"))
            .ok_or_else(|| PyValueError::new_err("timestamp out of range"))?;
        Ok(Self {
            monitor: monitor.clone().unbind(),
            market: market.into(),
            at,
            fixed,
            current,
            boundary: fixed && market == "US" && (local.hour(), local.minute()) == (20, 0),
            active,
            fixed_now,
        })
    }
    fn passes(&self) -> Vec<bool> {
        if self.boundary {
            vec![true, false]
        } else {
            vec![false]
        }
    }
    fn day(&self, py: Python<'_>, previous: bool) -> PyResult<Option<String>> {
        self.day_for(py, previous, false)
    }
    fn resolve<'py>(
        &self,
        py: Python<'py>,
        cache: &Bound<'py, PyAny>,
        day: &str,
        previous: bool,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let days = cache.get_item(1)?;
        if days.is_none() {
            return Err(PyValueError::new_err(cache.get_item(2)?.unbind()));
        }
        let kind = days.call_method1("get", (day,))?;
        self.window(py, &kind, previous, false)
    }
    fn cached<'py>(
        &self,
        service: &Bound<'py, PyAny>,
        key: &Bound<'py, PyAny>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let cache = service
            .getattr("session_calendars")?
            .downcast_into::<PyDict>()?;
        if let Some(value) = cache.get_item(key)? {
            if value.is_truthy()? && value.get_item(0)?.gt(self.current)? {
                return Ok(Some(value));
            }
        }
        let fresh = PyDict::new(service.py());
        for (key, value) in cache.iter() {
            if value.get_item(0)?.gt(self.current)? {
                fresh.set_item(key, value)?
            }
        }
        service.setattr("session_calendars", fresh)?;
        Ok(None)
    }
    #[pyo3(signature=(service,key,days,error))]
    fn remember<'py>(
        &self,
        service: &Bound<'py, PyAny>,
        key: &Bound<'py, PyAny>,
        days: &Bound<'py, PyAny>,
        error: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let expires = self.current + if error.is_none() { 900. } else { 60. };
        let entry = (expires, days, error).into_pyobject(service.py())?;
        service
            .getattr("session_calendars")?
            .set_item(key, &entry)?;
        Ok(entry)
    }
}
impl ScanSessionGate {
    fn window<'py>(
        &self,
        py: Python<'py>,
        kind: &Bound<'py, PyAny>,
        previous: bool,
        view: bool,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let args = (self.monitor.bind(py), &self.market, self.at, kind);
        let closing = self.fixed && self.fixed_now.bind(py).call1(args)?.is_truthy()?;
        if self.fixed && !closing && !view {
            return Ok(None);
        }
        let candidate = self.active.bind(py).call1((
            self.monitor.bind(py),
            &self.market,
            self.at,
            kind,
            closing,
            previous,
        ))?;
        if !candidate.is_truthy()? {
            return Ok(None);
        }
        if view
            || (candidate.getattr("start")?.le(self.current)?
                && candidate.getattr("deadline")?.gt(self.current)?)
        {
            Ok(Some(candidate))
        } else {
            Ok(None)
        }
    }
    fn day_for(&self, py: Python<'_>, previous: bool, view: bool) -> PyResult<Option<String>> {
        for kind in KINDS {
            if let Some(window) =
                self.window(py, kind.into_pyobject(py)?.as_any(), previous, view)?
            {
                return Ok(Some(window.getattr("trade_day")?.extract()?));
            }
        }
        Ok(None)
    }
}
#[pyfunction]
pub fn scan_schedule_state(
    service: &Bound<'_, PyAny>,
    monitor: &Bound<'_, PyAny>,
    now: f64,
    workspace: &Bound<'_, PyAny>,
    active: &Bound<'_, PyAny>,
    fixed_now: &Bound<'_, PyAny>,
) -> PyResult<&'static str> {
    let py = service.py();
    if !monitor.call_method1("get", ("enabled",))?.is_truthy()? {
        return Ok("paused");
    }
    let markets = service.call_method1("monitor_markets", (monitor, workspace))?;
    if !markets.is_truthy()? {
        return Ok("waiting");
    }
    let fixed = monitor.call_method1("get", ("schedule",))?.is_truthy()?;
    let mut state = "outside_session";
    for market in markets.try_iter()? {
        let market = market?.extract::<String>()?;
        let gate = ScanSessionGate::new(
            monitor,
            &market,
            now,
            fixed,
            now,
            active.clone().unbind(),
            fixed_now.clone().unbind(),
        )?;
        for previous in gate.passes() {
            let Some(day) = gate.day_for(py, previous, true)? else {
                continue;
            };
            let key = (&market, service.call_method0("feed_identity")?, &day);
            let cache = service
                .getattr("session_calendars")?
                .call_method1("get", (key,))?;
            if !cache.is_truthy()? || cache.get_item(0)?.le(now)? || cache.get_item(1)?.is_none() {
                state = "calendar_pending";
                continue;
            }
            let kind = cache.get_item(1)?.call_method1("get", (&day,))?;
            if kind.is_truthy()? {
                if gate.window(py, &kind, previous, true)?.is_some() {
                    return Ok("waiting");
                }
            } else if state != "calendar_pending" {
                state = "market_closed"
            }
        }
    }
    Ok(state)
}
