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
    pass: usize,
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
            pass: 0,
        })
    }
    fn passes(&self) -> Vec<bool> {
        if self.boundary {
            vec![true, false]
        } else {
            vec![false]
        }
    }
    /// A missing calendar suspends just this pass. At the US 20:00 boundary
    /// the prior session has priority over the next trading day's overnight window.
    fn probe<'py>(
        &mut self,
        service: &Bound<'py, PyAny>,
    ) -> PyResult<(
        Option<Bound<'py, PyAny>>,
        Option<(Bound<'py, PyTuple>, &'static str)>,
    )> {
        let py = service.py();
        let passes = self.passes();
        while let Some(&previous) = passes.get(self.pass) {
            let Some(day) = self.day_for(py, previous, false)? else {
                self.pass += 1;
                continue;
            };
            let key =
                (&self.market, service.call_method0("feed_identity")?, &day).into_pyobject(py)?;
            let Some(cached) = self.cached(service, key.as_any())? else {
                let symbol = if self.market == "US" {
                    "US.SPY"
                } else {
                    "SH.600000"
                };
                return Ok((None, Some((key, symbol))));
            };
            self.pass += 1;
            if let Some(window) = self.resolve(py, &cached, &day, previous)? {
                return Ok((Some(window), None));
            }
        }
        Ok((None, None))
    }
    fn received<'py>(
        &mut self,
        service: &Bound<'py, PyAny>,
        key: &Bound<'py, PyAny>,
        days: &Bound<'py, PyAny>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let py = service.py();
        let entry = self.remember(service, key, days, &py.None().into_bound(py))?;
        let previous = *self
            .passes()
            .get(self.pass)
            .ok_or_else(|| PyValueError::new_err("calendar request already completed"))?;
        self.pass += 1;
        self.resolve(
            py,
            entry.as_any(),
            &key.get_item(2)?.extract::<String>()?,
            previous,
        )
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

/// Recheck the monitor snapshot before fetching calendar data for a queued execution.
#[pyfunction]
pub fn scan_execution_window<'py>(
    monitor: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Option<(Bound<'py, PyAny>, bool, Bound<'py, PyAny>)>> {
    let py = job.py();
    let snapshot = job.call_method1("get", ("monitor_snapshot",))?;
    let revision = if snapshot.is_truthy()? {
        snapshot.call_method1("get", ("validity_revision",))?
    } else {
        py.None().into_bound(py)
    };
    if !monitor
        .call_method1("get", ("validity_revision",))?
        .eq(revision)?
        || !monitor.get_item("enabled")?.is_truthy()?
        || crate::monitor_settings::validity_status(monitor, &clock.call0()?)? != "active"
    {
        return Ok(None);
    }
    let plan = monitor.get_item("plan")?;
    let submitted = job.get_item("plan")?;
    for key in ["id", "version"] {
        if !plan.get_item(key)?.eq(submitted.get_item(key)?)? {
            return Ok(None);
        }
    }
    let now = clock.call0()?;
    let prior = job.call_method1("get", ("session_trigger", job.get_item("created")?))?;
    let trigger = job.call_method1("get", ("trigger_slot", prior))?;
    let age = now.sub(&trigger)?;
    if !age.ge(0)? || !age.lt(86460)? {
        return Ok(None);
    }
    Ok(Some((
        trigger,
        monitor.call_method1("get", ("schedule",))?.is_truthy()?,
        now,
    )))
}

/// Calendar I/O can outlive an eligible window. Clamp the deadline and read the clock again.
#[pyfunction]
pub fn scan_execution_deadline<'py>(
    monitor: &Bound<'py, PyAny>,
    session: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    replace: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    if !session.is_truthy()? {
        return Ok(None);
    }
    let validity = monitor.call_method1("get", ("validity",))?;
    let window = if validity.is_truthy()? && validity.call_method1("get", ("mode",))?.eq("until")? {
        let deadline = session.getattr("deadline")?;
        let expiry = validity.get_item("expires_at")?;
        let kwargs = PyDict::new(session.py());
        kwargs.set_item(
            "deadline",
            if expiry.lt(&deadline)? {
                expiry
            } else {
                deadline
            },
        )?;
        replace.call((session,), Some(&kwargs))?
    } else {
        session.clone()
    };
    let now = clock.call0()?;
    if window.getattr("start")?.le(&now)? && now.lt(window.getattr("deadline")?)? {
        Ok(Some(window))
    } else {
        Ok(None)
    }
}

use crate::scan_io::ScanRequest;

#[pyfunction]
pub fn scan_monitor_session(
    service: Py<PyAny>,
    app: &Bound<'_, PyAny>,
    monitor: &Bound<'_, PyAny>,
    market: &str,
    now: f64,
    fixed: bool,
    valid_at: Option<f64>,
) -> PyResult<ScanRequest> {
    let mut gate = ScanSessionGate::new(
        monitor,
        market,
        now,
        fixed,
        valid_at.unwrap_or(now),
        app.getattr("active_session")?.unbind(),
        app.getattr("fixed_now")?.unbind(),
    )?;
    let thread = app.getattr("asyncio")?.getattr("to_thread")?.unbind();
    Ok(ScanRequest::new(move |io| async move {
        loop {
            let (window, lookup) = Python::with_gil(|py| {
                gate.probe(service.bind(py)).map(|(window, lookup)| {
                    (
                        window.map(Bound::unbind),
                        lookup.map(|(key, symbol)| (key.unbind(), symbol)),
                    )
                })
            })?;
            let Some((key, symbol)) = lookup else {
                return Ok(window.unwrap_or_else(|| Python::with_gil(|py| py.None())));
            };
            let request = Python::with_gil(|py| {
                thread
                    .bind(py)
                    .call1((
                        service.bind(py).getattr("calendar")?.getattr("days")?,
                        symbol,
                    ))
                    .map(Bound::unbind)
            });
            let result = match request {
                Ok(request) => io.wait(request).await,
                Err(err) => Err(err),
            };
            let days = match result {
                Ok(days) => days,
                Err(err) => {
                    Python::with_gil(|py| -> PyResult<()> {
                        gate.remember(
                            service.bind(py),
                            key.bind(py),
                            &py.None().into_bound(py),
                            err.value(py).str()?.as_any(),
                        )?;
                        Ok(())
                    })?;
                    return Err(err);
                }
            };
            let window = Python::with_gil(|py| {
                gate.received(service.bind(py), key.bind(py), days.bind(py))
                    .map(|v| v.map(Bound::unbind))
            })?;
            if let Some(window) = window {
                return Ok(window);
            }
        }
    }))
}

#[pyfunction]
pub fn scan_execution_session<'py>(
    service: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    market: &Bound<'py, PyAny>,
    clock: Py<PyAny>,
    replace: Py<PyAny>,
) -> PyResult<ScanRequest> {
    let py = service.py();
    let monitor = service.call_method1("get", ("monitors", job.get_item("monitor_id")?))?;
    let window = scan_execution_window(&monitor, job, clock.bind(py))?;
    let request = if let Some((trigger, fixed, now)) = window {
        let options = PyDict::new(py);
        options.set_item("valid_at", now)?;
        Some(
            service
                .call_method(
                    "monitor_session",
                    (&monitor, market, trigger, fixed),
                    Some(&options),
                )?
                .unbind(),
        )
    } else {
        None
    };
    let monitor = monitor.unbind();
    Ok(ScanRequest::new(move |io| async move {
        let Some(request) = request else {
            return Ok(Python::with_gil(|py| py.None()));
        };
        let session = io.wait(request).await?;
        Python::with_gil(|py| {
            let window = scan_execution_deadline(
                monitor.bind(py),
                session.bind(py),
                clock.bind(py),
                replace.bind(py),
            )?;
            Ok(window.map(Bound::unbind).unwrap_or_else(|| py.None()))
        })
    }))
}
