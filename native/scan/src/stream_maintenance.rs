//! Drive subscription renewal and history repair on the provider event loop.
use crate::market_routes::attr;
use pyo3::{
    prelude::*,
    types::{PyDict, PySet},
};
use std::collections::VecDeque;

type Obj<'py> = Bound<'py, PyAny>;

enum Phase {
    Sleep,
    Expire,
    Pruned,
    Providers,
    Cleanup,
    Listeners,
    Repair,
    Refresh,
}

#[pyclass]
pub struct StreamMaintenance {
    app: Py<PyAny>,
    phase: Phase,
    pruned: f64,
    pending: VecDeque<Py<PyAny>>,
    current: Option<Py<PyAny>>,
}

fn now(app: &Obj<'_>) -> PyResult<f64> {
    app.getattr("time")?.call_method0("monotonic")?.extract()
}

fn expire(app: &Obj<'_>) -> PyResult<()> {
    let leases = app.getattr("strategy_leases")?.downcast_into::<PyDict>()?;
    let listeners = app.getattr("listeners")?.downcast_into::<PyDict>()?;
    for (key, lease) in leases
        .items()
        .iter()
        .map(|entry| entry.extract::<(Obj, Obj)>())
        .collect::<PyResult<Vec<_>>>()?
    {
        if lease.get_item(1)?.extract::<f64>()? < now(app)? {
            if let Some(set) = listeners.get_item(&key)? {
                set.downcast::<PySet>()?.discard(lease.get_item(0)?)?;
            }
            leases.del_item(key)?;
        }
    }
    Ok(())
}

fn snapshot(items: Obj<'_>) -> PyResult<VecDeque<Py<PyAny>>> {
    items.try_iter()?.map(|item| Ok(item?.unbind())).collect()
}

fn refresh<'py>(app: &Obj<'py>, key: &Obj<'py>) -> PyResult<Obj<'py>> {
    let days = app.call_method1("default_history_days", (key.get_item(1)?, key.get_item(0)?))?;
    app.call_method1("refresh_history", (key, days, true))
}

impl StreamMaintenance {
    fn step<'py>(&mut self, py: Python<'py>) -> PyResult<Obj<'py>> {
        let app = self.app.bind(py);
        let runtime = app.getattr("asyncio")?;
        let streams = app.getattr("streams")?;
        let market = app.getattr("market_data")?;
        loop {
            match self.phase {
                Phase::Sleep => {
                    self.phase = Phase::Expire;
                    return runtime.call_method1("sleep", (20,));
                }
                Phase::Expire => {
                    expire(app)?;
                    self.phase = Phase::Pruned;
                    if now(app)? - self.pruned > 86400. {
                        return runtime.call_method1("to_thread", (app.getattr("prune_cache")?,));
                    }
                    self.phase = Phase::Providers;
                    return runtime
                        .call_method1("to_thread", (streams.getattr("unsubscribe_unused")?,));
                }
                Phase::Pruned => {
                    self.pruned = now(app)?;
                    self.phase = Phase::Providers;
                    return runtime
                        .call_method1("to_thread", (streams.getattr("unsubscribe_unused")?,));
                }
                Phase::Providers => {
                    self.pending = snapshot(market.call_method0("configured_providers")?)?;
                    self.phase = Phase::Cleanup;
                }
                Phase::Cleanup => {
                    if let Some(provider) = self.pending.pop_front() {
                        if let Some(cleanup) = attr(provider.bind(py), "cleanup")? {
                            if cleanup.is_truthy()? {
                                return runtime.call_method1("to_thread", (cleanup,));
                            }
                        }
                    } else {
                        self.phase = Phase::Listeners;
                    }
                }
                Phase::Listeners => {
                    self.pending = snapshot(app.getattr("listeners")?)?;
                    self.phase = Phase::Repair;
                }
                Phase::Repair => {
                    let Some(key) = self.pending.pop_front() else {
                        self.phase = Phase::Sleep;
                        continue;
                    };
                    let key = key.into_bound(py);
                    if !app.getattr("listeners")?.get_item(&key)?.is_truthy()? {
                        continue;
                    }
                    if !app.call_method1("stream_connected", (&key,))?.is_truthy()? {
                        let meta = market
                            .call_method1("metadata", (key.get_item(0)?, key.get_item(1)?))?;
                        if meta.get_item("live_supported")?.is_truthy()? {
                            let action = runtime
                                .call_method1("to_thread", (streams.getattr("subscribe")?, &key))?;
                            self.current = Some(key.unbind());
                            self.phase = Phase::Refresh;
                            return Ok(action);
                        }
                    } else {
                        let last = app
                            .getattr("last_fetch")?
                            .call_method1("get", (app.call_method1("cache_key", (&key,))?, 0))?
                            .extract::<f64>()?;
                        let interval = app.getattr("REFRESH")?.extract::<f64>()?.max(600.);
                        if now(app)? - last <= interval {
                            continue;
                        }
                    }
                    return refresh(app, &key);
                }
                Phase::Refresh => {
                    self.phase = Phase::Repair;
                    let key = self.current.take().unwrap();
                    return refresh(app, key.bind(py));
                }
            }
        }
    }

    fn record(&mut self, py: Python<'_>, error: PyErr) -> PyResult<()> {
        let app = self.app.bind(py);
        if !error.is_instance_of::<pyo3::exceptions::PyException>(py) {
            return Err(error);
        }
        if matches!(self.phase, Phase::Repair | Phase::Refresh) {
            self.phase = Phase::Repair;
            self.current = None;
            if error
                .value(py)
                .is_instance(&app.getattr("QuotePermissionError")?)?
            {
                return Ok(());
            }
        } else {
            self.pending.clear();
            self.phase = Phase::Sleep;
        }
        app.getattr("streams")?
            .setattr("last_error", error.value(py).str()?)
    }
}

#[pymethods]
impl StreamMaintenance {
    #[new]
    fn new(app: Py<PyAny>) -> Self {
        Self {
            app,
            phase: Phase::Sleep,
            pruned: 0.,
            pending: VecDeque::new(),
            current: None,
        }
    }
    #[pyo3(signature=(error=None))]
    fn advance<'py>(&mut self, py: Python<'py>, error: Option<Obj<'py>>) -> PyResult<Obj<'py>> {
        if let Some(error) = error {
            self.record(py, PyErr::from_value(error))?;
        }
        loop {
            match self.step(py) {
                Ok(task) => return Ok(task),
                Err(error) => self.record(py, error)?,
            }
        }
    }
}
