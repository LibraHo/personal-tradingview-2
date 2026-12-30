//! Advance one scan between async host calls. Never hold a database transaction
//! or a Python borrow across an await.
use super::{Obj, ScanExecution};
use crate::{
    scan_batch::{scan_job_save_row, scan_job_settle},
    session_compat::monitor_symbol_market,
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Select,
    BeforeLoad,
    Load,
    BeforeEvaluation,
    Evaluate,
    Confirm,
}

type Step = (Option<&'static str>, String, String);

#[pyclass]
pub struct ScanWork {
    batch: Py<PyAny>,
    targets: Py<PyList>,
    next: usize,
    current: usize,
    deferred: VecDeque<(usize, String)>,
    retrying: bool,
    phase: Phase,
    symbol: String,
    period: String,
    loads: VecDeque<String>,
    evaluations: VecDeque<String>,
    data: Py<PyDict>,
    errors: Py<PyDict>,
    row: Py<PyDict>,
    session: Py<PyAny>,
    evaluated: Py<PyAny>,
    triggered: Py<PyAny>,
}

impl ScanWork {
    fn select(&mut self, py: Python<'_>) -> PyResult<bool> {
        while self.loads.is_empty() && self.evaluations.is_empty() {
            let targets = self.targets.bind(py);
            if self.triggered.bind(py).is_truthy()? {
                return Ok(false);
            }
            let batch = self.batch.bind(py);
            let (remaining, needed): (Vec<String>, Vec<String>) = if self.next < targets.len() {
                self.current = self.next;
                self.next += 1;
                self.symbol = targets.get_item(self.current)?.get_item("symbol")?.extract()?;
                batch.call_method1("work", (&self.symbol,))?.extract()?
            } else if let Some((index, period)) = self.deferred.pop_front() {
                self.retrying = true;
                self.current = index;
                self.symbol = targets.get_item(index)?.get_item("symbol")?.extract()?;
                let inputs = batch.call_method1("retry_inputs", (&period,))?.extract()?;
                (vec![period], inputs)
            } else {
                return Ok(false);
            };
            if remaining.is_empty() {
                continue;
            }
            self.loads = needed.into();
            self.evaluations = remaining.into();
            // Separate dictionaries per symbol: history evaluators may retain their inputs.
            self.data = PyDict::new(py).unbind();
            self.errors = PyDict::new(py).unbind();
        }
        if let Some(period) = self.loads.pop_front() {
            self.period = period;
            self.phase = Phase::BeforeLoad;
        } else if let Some(period) = self.evaluations.pop_front() {
            self.period = period;
            self.phase = Phase::BeforeEvaluation;
        }
        Ok(true)
    }

    fn prepare(&mut self, session: &Obj<'_>) -> PyResult<()> {
        let py = session.py();
        self.session = session.clone().unbind();
        if self.phase == Phase::BeforeLoad {
            self.phase = Phase::Load;
        } else {
            let target = self.targets.bind(py).get_item(self.current)?;
            self.row = ScanExecution::row(
                target.downcast()?,
                &target.get_item("symbol")?,
                &self.period,
                session,
            )?
            .unbind();
            self.phase = Phase::Evaluate;
        }
        Ok(())
    }

    fn record<'py>(
        &mut self,
        run: &ScanExecution,
        service: &Obj<'py>,
        clock: &Obj<'py>,
    ) -> PyResult<bool> {
        let py = service.py();
        let row = self.row.bind(py);
        let (recorded, receipt) = run.receipt(
            self.batch.bind(py),
            service,
            row,
            self.data.bind(py),
            self.evaluated.bind(py).downcast()?,
            self.session.bind(py),
            clock,
        )?;
        if recorded {
            let rejected = receipt.is(&false.into_pyobject(py)?);
            self.triggered = receipt.clone().unbind();
            if rejected {
                return Ok(false);
            }
            if receipt.is_truthy()? {
                row.call_method1("update", (receipt,))?;
                row.set_item("status", "matched")?;
            }
        }
        Ok(true)
    }

    fn failed(&self, job: &Obj<'_>, error: &Obj<'_>, clock: &Obj<'_>) -> PyResult<()> {
        let row = self.row.bind(job.py());
        row.set_item("status", "failed")?;
        let detail = error.str()?.to_string();
        if detail.contains("指标历史不足") && detail.contains("可用历史已到边界") {
            row.set_item("failure_kind", "insufficient_history")?;
        } else if crate::scan_batch::scan_throttle_delay(&detail).is_some() {
            row.set_item("failure_kind", "rate_limit")?;
        }
        row.set_item("error", detail)?;
        row.set_item("detected_at", clock.call0()?)?;
        job.get_item("failures")?.call_method1("append", (row,))?;
        Ok(())
    }
}

#[pymethods]
impl ScanWork {
    #[new]
    pub(super) fn new(py: Python<'_>, targets: Py<PyList>, batch: Py<PyAny>) -> Self {
        Self {
            batch,
            targets,
            next: 0,
            current: 0,
            deferred: VecDeque::new(),
            retrying: false,
            phase: Phase::Select,
            symbol: String::new(),
            period: String::new(),
            loads: VecDeque::new(),
            evaluations: VecDeque::new(),
            data: PyDict::new(py).unbind(),
            errors: PyDict::new(py).unbind(),
            row: PyDict::new(py).unbind(),
            session: py.None(),
            evaluated: py.None(),
            triggered: py.None(),
        }
    }

    #[pyo3(signature=(run,service,contexts=None))]
    fn request<'py>(
        &self,
        run: &ScanExecution,
        service: &Obj<'py>,
        contexts: Option<&Obj<'py>>,
    ) -> PyResult<Obj<'py>> {
        let py = service.py();
        // Session probes neither publish a scan phase nor change the provider's
        // adjustment. Loading and evaluating must see the same price basis.
        if let (Some(stack), Some(phase)) = (contexts, self.phase_name()) {
            let progress = service.call_method1(
                "scan_phase",
                (run.job.bind(py), phase, &self.symbol, &self.period),
            )?;
            stack.call_method1("enter_context", (progress,))?;
            if run.raw_prices {
                let prices = service
                    .getattr("main")?
                    .call_method1("chart_prices", (&self.symbol, "none"))?;
                stack.call_method1("enter_context", (prices,))?;
            }
        }
        let plan = run.plan.bind(py);
        match self.phase {
            Phase::Load => {
                let options = ScanExecution::load_options(self.session.bind(py), &self.period)?;
                options.set_item("live", plan.call_method1("get", ("live", true))?)?;
                service.call_method("load", (&self.symbol, &self.period), Some(&options))
            }
            Phase::Evaluate => {
                self.batch
                    .bind(py)
                    .call_method1("check_inputs", (&self.period, self.errors.bind(py)))?;
                service.call_method1(
                    "evaluate_history",
                    (
                        self.data.bind(py),
                        plan,
                        &self.period,
                        run.monitor.bind(py),
                        &self.symbol,
                    ),
                )
            }
            Phase::BeforeLoad | Phase::BeforeEvaluation | Phase::Confirm => {
                let market =
                    monitor_symbol_market(pyo3::types::PyString::new(py, &self.symbol).as_any())?;
                service.call_method1("execution_session", (run.job.bind(py), market))
            }
            Phase::Select => Err(pyo3::exceptions::PyRuntimeError::new_err(
                "no pending scan operation",
            )),
        }
    }

    fn advance<'py>(
        &mut self,
        run: &ScanExecution,
        service: &Obj<'py>,
        clock: &Obj<'py>,
        validity: &Obj<'py>,
        value: &Obj<'py>,
        error: &Obj<'py>,
    ) -> PyResult<Option<Step>> {
        Ok(self
            .advance_work(run, service, clock, validity, value, error)?
            .then(|| (self.phase_name(), self.symbol.clone(), self.period.clone())))
    }
}

impl ScanWork {
    pub(super) fn advance_work<'py>(
        &mut self,
        run: &ScanExecution,
        service: &Obj<'py>,
        clock: &Obj<'py>,
        validity: &Obj<'py>,
        value: &Obj<'py>,
        error: &Obj<'py>,
    ) -> PyResult<bool> {
        let py = service.py();
        let job = run.job.bind(py);
        let monitor = run.monitor.bind(py);
        let halt = || service.call_method1("halt_requested", (job,))?.is_truthy();
        // A monitor can be paused or cancelled during an asynchronous session
        // lookup. Recheck before starting provider work or publishing a signal.
        if matches!(
            self.phase,
            Phase::BeforeLoad | Phase::BeforeEvaluation | Phase::Confirm
        ) && halt()?
        {
            return Ok(false);
        }
        match self.phase {
            Phase::Select => {}
            Phase::BeforeLoad | Phase::BeforeEvaluation => {
                if !error.is_none() {
                    return Err(PyErr::from_value(error.clone()));
                }
                if value.is_truthy()? {
                    self.prepare(value)?;
                    return Ok(true);
                }
                if self.phase == Phase::BeforeLoad {
                    self.loads.clear()
                } else {
                    self.evaluations.clear()
                }
            }
            Phase::Load => {
                if error.is_none() {
                    self.data.bind(py).set_item(&self.period, value)?;
                } else {
                    let detail = py
                        .import("builtins")?
                        .call_method1("getattr", (error, "detail", error))?;
                    self.errors.bind(py).set_item(&self.period, detail.str()?)?;
                }
                if halt()? {
                    return Ok(false);
                }
            }
            Phase::Evaluate | Phase::Confirm => {
                // After a slow evaluation, recheck the session before recording any signal.
                if self.phase == Phase::Evaluate && error.is_none() {
                    if halt()? {
                        return Ok(false);
                    }
                    self.evaluated = value.clone().unbind();
                    if monitor.is_truthy()? {
                        self.phase = Phase::Confirm;
                        return Ok(true);
                    }
                }
                let result = if !error.is_none() {
                    Err(PyErr::from_value(error.clone()))
                } else if self.phase == Phase::Confirm && !value.is_truthy()? {
                    Ok(false)
                } else {
                    self.record(run, service, clock)
                };
                let save = match result {
                    Ok(accepted) => accepted,
                    Err(failure) => {
                        if !failure.is_instance_of::<pyo3::exceptions::PyException>(py) {
                            return Err(failure);
                        }
                        if halt()? {
                            return Ok(false);
                        }
                        // Defer only a failed read/evaluation, never replay a
                        // receipt or a side effect. Save one final row per pair.
                        if !self.retrying && self.phase == Phase::Evaluate && !error.is_none()
                            && crate::scan_batch::scan_throttle_delay(
                                &failure.value(py).str()?.to_string(),
                            ).is_some()
                        {
                            self.deferred.push_back((self.current, self.period.clone()));
                            self.evaluated = py.None();
                            if !self.select(py)? {
                                return Ok(false);
                            }
                            if !monitor.is_truthy()? {
                                self.prepare(&py.None().into_bound(py))?;
                            }
                            return Ok(true);
                        }
                        self.failed(job, failure.value(py).as_any(), clock)?;
                        true
                    }
                };
                self.evaluated = py.None();
                if !save
                    || scan_job_save_row(
                        service,
                        job.downcast()?,
                        self.row.bind(py),
                        self.triggered.bind(py),
                    )?
                {
                    self.evaluations.clear();
                }
            }
        }
        if !self.select(py)? {
            if !halt()? {
                scan_job_settle(
                    service,
                    job.downcast()?,
                    monitor,
                    self.triggered.bind(py),
                    clock,
                    validity,
                )?;
            }
            return Ok(false);
        }
        if !monitor.is_truthy()? {
            self.prepare(&py.None().into_bound(py))?
        }
        Ok(true)
    }

    fn phase_name(&self) -> Option<&'static str> {
        match self.phase {
            Phase::Load => Some("loading"),
            Phase::Evaluate => Some("evaluating"),
            _ => None,
        }
    }
}
