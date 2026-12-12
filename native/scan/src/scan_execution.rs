//! Scope resolution and monitor eligibility for one resumed or freshly submitted scan.
#[path = "scan_work.rs"]
pub mod work;

use crate::{
    python_db::with_connection,
    scan_execution_scope::{
        scan_candidate_markets, scan_eligible_targets, scan_freeze_targets, scan_recover_targets,
    },
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySet},
};
type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn needs_raw_prices(plan: &Obj<'_>) -> PyResult<bool> {
    for rule in plan.get_item("rules")?.try_iter()? {
        let rule = rule?;
        for side in ["left", "right"] {
            let name = rule.get_item(side)?.get_item("name")?;
            if name.eq("CHIEF_RESONANCE")? || name.eq("CHIEF_RESONANCE_PANE")? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[pyclass]
pub struct ScanExecution {
    #[pyo3(get)]
    plan: Py<PyAny>,
    #[pyo3(get)]
    raw_prices: bool,
    #[pyo3(get)]
    candidates: Py<PyAny>,
    job: Py<PyAny>,
    monitor: Py<PyAny>,
    scope: Py<PyAny>,
    targets: Py<PyAny>,
    zones: Py<PyAny>,
    boards: Option<Py<PyAny>>,
    freeze: bool,
}
#[pymethods]
impl ScanExecution {
    #[new]
    fn new<'py>(
        job: &Obj<'py>,
        monitor: &Obj<'py>,
        supplied: &Obj<'py>,
        zones: &Obj<'py>,
    ) -> PyResult<Self> {
        let py = job.py();
        let saved = job.call_method1("get", ("execution_plan",))?;
        let plan = if saved.is_truthy()? {
            saved
        } else {
            job.get_item("plan")?
        };
        let raw_prices = needs_raw_prices(&plan)?;
        let mut targets = job.call_method1("get", ("targets",))?;
        if !targets.is_truthy()? {
            if monitor.is_truthy()? {
                targets = monitor.call_method1("get", ("targets",))?;
            }
            if !targets.is_truthy()? {
                targets = supplied.clone();
            }
        }
        let all = PyDict::new(py);
        all.set_item("kind", "all")?;
        let scope = plan.call_method1("get", ("scope", all))?;
        let candidates = scan_candidate_markets(&targets, &scope, zones)?;
        Ok(Self {
            plan: plan.unbind(),
            raw_prices,
            candidates: candidates.unbind(),
            job: job.clone().unbind(),
            monitor: monitor.clone().unbind(),
            scope: scope.unbind(),
            targets: targets.unbind(),
            zones: zones.clone().unbind(),
            boards: None,
            freeze: false,
        })
    }

    fn eligible(
        &self,
        service: &Obj<'_>,
        markets: &Bound<'_, PySet>,
        clock: &Obj<'_>,
        validity: &Obj<'_>,
    ) -> PyResult<bool> {
        let py = service.py();
        let monitor = self.monitor.bind(py);
        if !monitor.is_truthy()? || !markets.is_empty() {
            return Ok(true);
        }
        // The calendar lookup awaited provider I/O. A persisted monitor run
        // may now have a user pause/cancel that takes priority over expiry.
        let job = self.job.bind(py);
        if job.call_method1("get", ("monitor_id",))?.is_truthy()?
            && service
                .call_method1("halt_requested", (job,))?
                .is_truthy()?
        {
            return Ok(false);
        }
        let current = service.call_method1("get", ("monitors", monitor.get_item("id")?))?;
        let status = validity.call1((current, clock.call0()?))?;
        let message = if status.eq("expired")? {
            "监控已到期"
        } else if status.eq("triggered")? {
            "一次性监控已触发"
        } else {
            "已停用或已离开本次监控时段"
        };
        for (key, value) in [("status", "cancelled"), ("phase", "finished")] {
            job.set_item(key, value)?;
        }
        job.set_item("finished", clock.call0()?)?;
        job.set_item("error", message)?;
        service.call_method1("put", ("jobs", job))?;
        Ok(false)
    }

    fn resolution<'py>(
        &mut self,
        service: &Obj<'py>,
        available: &Obj<'py>,
    ) -> PyResult<Option<Obj<'py>>> {
        let py = service.py();
        let monitor = self.monitor.bind(py);
        let scope = self.scope.bind(py);
        self.freeze = monitor.is_truthy()?
            && !monitor
                .call_method1("get", ("follow_watchlists", true))?
                .is_truthy()?
            && self.targets.bind(py).is_none();
        if self.freeze && scope.call_method1("get", ("kind",))?.eq("members")? {
            let source = monitor.call_method1("get", ("frozen_boards", PyDict::new(py)))?;
            self.boards = Some(py.get_type::<PyDict>().call1((source,))?.unbind());
        }
        if !self.targets.bind(py).is_none() {
            return Ok(None);
        }
        let options = PyDict::new(py);
        options.set_item("cached_names_only", true)?;
        let snapshot = self
            .job
            .bind(py)
            .call_method1("get", ("scope_snapshot", PyDict::new(py)))?;
        if snapshot
            .call_method1("get", ("basis",))?
            .eq("submission_watchlists")?
        {
            options.set_item("snapshot", snapshot)?;
        }
        if monitor.is_truthy()? {
            options.set_item("market_available", available)?;
        }
        if let Some(boards) = &self.boards {
            options.set_item("frozen_boards", boards.bind(py))?;
        }
        Ok(Some(service.call_method(
            "resolve",
            (scope,),
            Some(&options),
        )?))
    }

    #[staticmethod]
    fn load_options<'py>(
        session: &Bound<'py, PyAny>,
        period: &str,
    ) -> PyResult<Bound<'py, PyDict>> {
        let options = PyDict::new(session.py());
        if session.is_truthy()? {
            options.set_item("mode", session.getattr("mode")?)?;
            options.set_item("session_end", session.getattr("deadline")?)?;
            if !session.call_method1("close_for", (period,))?.is_none() {
                options.set_item(
                    "review_close",
                    session.call_method1("close_for", (period,))?,
                )?;
            }
        }
        Ok(options)
    }
    #[staticmethod]
    fn row<'py>(
        target: &Bound<'py, PyDict>,
        symbol: &Bound<'py, PyAny>,
        period: &str,
        session: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let row = target.copy()?;
        row.set_item("period", period)?;
        row.set_item(
            "market",
            crate::session_compat::monitor_symbol_market(symbol)?,
        )?;
        if session.is_truthy()? {
            if period.ends_with('m') {
                row.set_item("session_mode", session.getattr("mode")?)?;
            } else {
                row.set_item("session_mode", "regular")?;
            }
        }
        Ok(row)
    }
    fn receipt<'py>(
        &self,
        batch: &Obj<'py>,
        service: &Obj<'py>,
        row: &Bound<'py, PyDict>,
        data: &Bound<'py, PyDict>,
        evaluated: &Bound<'py, PyList>,
        session: &Obj<'py>,
        clock: &Obj<'py>,
    ) -> PyResult<(bool, Obj<'py>)> {
        let py = service.py();
        let job = self.job.bind(py);
        let monitor = self.monitor.bind(py);
        let period_obj = row.as_any().get_item("period")?;
        let period = period_obj.downcast::<pyo3::types::PyString>()?.to_cow()?;
        let period = period.as_ref();
        let coverage = evaluated.get_item(0)?.get_item("time")?;
        let mut interval = py.None().into_bound(py);
        let mut values = evaluated.clone();
        if monitor.is_truthy()? && session.is_truthy()? {
            values = crate::extended_session::session_values(
                py,
                evaluated,
                &data.as_any().get_item(period)?,
                session,
                period,
                &clock.call0()?,
            )?;
            if !session.call_method1("close_for", (period,))?.is_none() {
                row.set_item(
                    "review_close",
                    session.call_method1("close_for", (period,))?,
                )?;
            } else if row.as_any().get_item("market")?.eq("CN")?
                && period.ends_with('m')
                && !monitor.call_method1("get", ("schedule",))?.is_truthy()?
            {
                interval = pyo3::types::PyTuple::new(
                    py,
                    [session.getattr("start")?, session.getattr("end")?],
                )?
                .into_any();
            }
        }
        let expiry = if let Ok(native) = batch.extract::<PyRef<crate::scan_batch::ScanBatch>>() {
            native.project(py, row, &values, data, period, clock)?
        } else {
            batch.call_method1("project", (row, &values, data, period, clock))?
        };
        let saved = job.call_method1("get", ("reuse_before", &expiry))?;
        job.set_item(
            "reuse_before",
            if saved.lt(&expiry)? { saved } else { expiry },
        )?;
        if monitor.is_truthy()? && (!values.is_empty() || interval.is_truthy()?) {
            let args = PyDict::new(py);
            args.set_item("coverage_start", coverage)?;
            args.set_item("interval_window", interval)?;
            args.set_item("evaluated", evaluated)?;
            args.set_item("job_id", job.get_item("id")?)?;
            let result = service.call_method(
                "record",
                (monitor, self.plan.bind(py), row, values),
                Some(&args),
            )?;
            return Ok((true, result));
        }
        Ok((false, py.None().into_bound(py)))
    }
    fn ready<'py>(
        &self,
        service: &Obj<'py>,
        resolved: &Obj<'py>,
        markets: &Bound<'py, PySet>,
        module: &Obj<'py>,
    ) -> PyResult<(Obj<'py>, Obj<'py>)> {
        let py = service.py();
        let job = self.job.bind(py);
        let monitor = self.monitor.bind(py);
        let scope = self.scope.bind(py);
        let mut targets = self.targets.bind(py).clone();
        if targets.is_none() {
            targets = resolved.clone();
            scan_recover_targets(targets.downcast::<PyList>()?, job)?;
        }
        let overrides = job.call_method1("get", ("retry_periods", PyDict::new(py)))?;
        if self.freeze {
            let none = py.None().into_bound(py);
            let boards = self.boards.as_ref().map(|v| v.bind(py)).unwrap_or(&none);
            with_connection(&service.getattr("db")?, |db| {
                scan_freeze_targets(
                    db,
                    monitor,
                    job,
                    scope,
                    &targets,
                    boards,
                    &module.getattr("dump")?,
                    &module.getattr("time")?.getattr("time")?,
                )
            })?;
        }
        if monitor.is_truthy()? {
            targets = scan_eligible_targets(job, &targets, scope, markets, self.zones.bind(py))?
                .into_any();
        }
        let batch = module.getattr("_native_batch")?.call1((
            self.plan.bind(py),
            overrides,
            job.get_item("results")?,
        ))?;
        let total = batch.call_method1("total", (&targets,))?;
        job.set_item("targets", &targets)?;
        job.set_item("total", total)?;
        Ok((targets, batch))
    }
}

use crate::scan_io::{Io, ScanRequest};
use work::ScanWork;

#[pyfunction]
pub fn scan_execute(
    service: Py<PyAny>,
    app: Py<PyAny>,
    job: &Obj<'_>,
    monitor: &Obj<'_>,
    targets: &Obj<'_>,
) -> PyResult<ScanRequest> {
    let py = job.py();
    let run = ScanExecution::new(job, monitor, targets, &app.bind(py).getattr("ZONES")?)?;
    Ok(ScanRequest::new(move |io| run.execute(io, service, app)))
}

impl ScanExecution {
    async fn execute(mut self, io: Io, service: Py<PyAny>, app: Py<PyAny>) -> PyResult<Py<PyAny>> {
        let markets = Python::with_gil(|py| PySet::empty(py).map(Bound::unbind))?;
        let available = Python::with_gil(|py| -> PyResult<_> {
            if !self.monitor.bind(py).is_truthy()? {
                return Ok(py.None());
            }
            Ok(py
                .import("functools")?
                .call_method1(
                    "partial",
                    (
                        service.bind(py).getattr("execution_session")?,
                        self.job.bind(py),
                    ),
                )?
                .unbind())
        })?;
        if !Python::with_gil(|py| available.is_none(py)) {
            let candidates = Python::with_gil(|py| {
                self.candidates
                    .bind(py)
                    .try_iter()?
                    .map(|v| v.map(Bound::unbind))
                    .collect::<PyResult<Vec<_>>>()
            })?;
            for market in candidates {
                let pending = Python::with_gil(|py| {
                    available
                        .bind(py)
                        .call1((market.bind(py),))
                        .map(Bound::unbind)
                })?;
                let session = io.wait(pending).await?;
                Python::with_gil(|py| -> PyResult<()> {
                    if session.bind(py).is_truthy()? {
                        markets.bind(py).add(market)?;
                    }
                    Ok(())
                })?;
            }
        }
        let eligible = Python::with_gil(|py| {
            self.eligible(
                service.bind(py),
                markets.bind(py),
                &app.bind(py).getattr("time")?.getattr("time")?,
                &app.bind(py).getattr("validity_status")?,
            )
        })?;
        if !eligible {
            return Ok(Python::with_gil(|py| py.None()));
        }
        let pending = Python::with_gil(|py| {
            self.resolution(service.bind(py), available.bind(py))
                .map(|v| v.map(Bound::unbind))
        })?;
        let resolved = match pending {
            Some(pending) => io.wait(pending).await?,
            None => Python::with_gil(|py| py.None()),
        };
        let work = Python::with_gil(|py| -> PyResult<_> {
            let service = service.bind(py);
            let (targets, batch) =
                self.ready(service, resolved.bind(py), markets.bind(py), app.bind(py))?;
            let job = self.job.bind(py);
            if service
                .call_method1("halt_requested", (job,))?
                .is_truthy()?
            {
                return Ok(None);
            }
            service.call_method1("put", ("jobs", job))?;
            let work = ScanWork::new(
                py,
                targets.downcast_into::<PyList>()?.unbind(),
                batch.unbind(),
            );
            Ok(Some(Py::new(py, work)?))
        })?;
        let Some(work) = work else {
            return Ok(Python::with_gil(|py| py.None()));
        };
        let run = Python::with_gil(|py| Py::new(py, self))?;
        let mut outcome: PyResult<Py<PyAny>> = Ok(Python::with_gil(|py| py.None()));
        loop {
            let pending = Python::with_gil(|py| -> PyResult<_> {
                let module = app.bind(py);
                let none = py.None().into_bound(py);
                let (value, error) = match &outcome {
                    Ok(value) => (value.bind(py), &none),
                    Err(error) => (&none, error.value(py).as_any()),
                };
                let state = run.borrow(py);
                let next = work.borrow_mut(py).advance(
                    &state,
                    service.bind(py),
                    &module.getattr("time")?.getattr("time")?,
                    &module.getattr("validity_status")?,
                    value,
                    error,
                )?;
                let Some((phase, symbol, period)) = next else {
                    return Ok(None);
                };
                // Leave context-manager entry and cancellation cleanup on the awaiting task.
                let request = module.call_method1(
                    "_scan_step",
                    (
                        service.bind(py),
                        state.job.bind(py),
                        run.bind(py),
                        work.bind(py),
                        phase,
                        symbol,
                        period,
                    ),
                )?;
                Ok(Some(request.unbind()))
            })?;
            let Some(pending) = pending else {
                return Ok(Python::with_gil(|py| py.None()));
            };
            outcome = io.wait(pending).await;
        }
    }
}
