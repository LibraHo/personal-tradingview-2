//! History refresh and scanner tail requests run under the caller's per-key
//! asyncio lock. No lock guard or Python borrow crosses a suspension point.
use crate::{
    history_request::{history_admit, history_receipt},
    scan_io::{Io, ScanRequest},
};
use pyo3::{exceptions::PyException, prelude::*, types::PyDict};

enum Admission {
    Cached(Py<PyAny>),
    Fetch(PyResult<Py<PyAny>>),
}

struct Fetch {
    app: Py<PyAny>,
    key: Py<PyAny>,
    days: Py<PyAny>,
    started: f64,
}

impl Fetch {
    async fn store(&self, io: &Io) -> PyResult<()> {
        let save = Python::with_gil(|py| {
            let app = self.app.bind(py);
            app.getattr("asyncio")?
                .call_method1(
                    "to_thread",
                    (app.getattr("save_sync_state")?, &self.key, &self.days),
                )
                .map(Bound::unbind)
        })?;
        io.wait(save).await?;
        Ok(())
    }

    fn receipt(&self, failure: Option<PyErr>) -> PyResult<Py<PyAny>> {
        Python::with_gil(|py| {
            let error = match failure {
                Some(e) if !e.is_instance_of::<PyException>(py) => return Err(e),
                Some(e) => e.into_value(py).into_any(),
                None => py.None(),
            };
            history_receipt(self.app.bind(py), self.key.bind(py), error.bind(py)).map(Bound::unbind)
        })
    }

    async fn refresh(self, io: Io, force: bool) -> PyResult<Py<PyAny>> {
        let read = Python::with_gil(|py| {
            let app = self.app.bind(py);
            app.getattr("asyncio")?
                .call_method1("to_thread", (app.getattr("sync_state")?, &self.key))
                .map(Bound::unbind)
        })?;
        let coverage = io.wait(read).await?;
        let decision = Python::with_gil(|py| -> PyResult<_> {
            let app = self.app.bind(py);
            let key = self.key.bind(py);
            let days = self.days.bind(py);
            let state = coverage.bind(py);
            let known = state.get_item(0)?;
            let success = state.get_item(1)?;
            let latest = state.get_item(2)?;
            let (fetch, failure) =
                history_admit(app, key, days, &known, &success, force, self.started)?;
            if !fetch {
                return Ok(Admission::Cached(failure.unbind()));
            }
            let pending = (|| {
                let span = if known.is_truthy()? {
                    app.call_method1("refresh_span", (key, days, known, latest, success))?
                } else {
                    days.clone()
                };
                let history = app.getattr("market_data")?.getattr("history")?;
                app.getattr("asyncio")?
                    .call_method1("to_thread", (history, key, span))
                    .map(Bound::unbind)
            })();
            Ok(Admission::Fetch(pending))
        })?;
        let outcome = match decision {
            Admission::Cached(value) => return Ok(value),
            Admission::Fetch(Ok(request)) => io.wait(request).await,
            Admission::Fetch(Err(error)) => Err(error),
        };
        if let Err(error) = outcome {
            return self.receipt(Some(error));
        }
        // Persistence errors must propagate, never enter provider backoff.
        self.store(&io).await?;
        self.receipt(None)
    }

    async fn tail(self, io: Io) -> PyResult<Py<PyAny>> {
        let fetch = Python::with_gil(|py| -> PyResult<_> {
            let app = self.app.bind(py);
            let scope = app.call_method1("cache_key", (&self.key,))?;
            if !app
                .getattr("last_fetch")?
                .call_method1("get", (scope, 0))?
                .lt(self.started)?
            {
                return Ok(None);
            }
            let history = app.getattr("market_data")?.getattr("history")?;
            Ok(Some(
                app.getattr("asyncio")?
                    .call_method1("to_thread", (history, &self.key, &self.days))?
                    .unbind(),
            ))
        })?;
        if let Some(fetch) = fetch {
            let count = io.wait(fetch).await?;
            if Python::with_gil(|py| count.bind(py).is_truthy())? {
                self.store(&io).await?;
                Python::with_gil(|py| {
                    let app = self.app.bind(py);
                    let now = app.getattr("time")?.call_method0("monotonic")?;
                    app.getattr("last_fetch")?
                        .set_item(app.call_method1("cache_key", (&self.key,))?, now)
                })?;
            }
        }
        let pending = Python::with_gil(|py| {
            let app = self.app.bind(py);
            app.getattr("asyncio")?
                .call_method1(
                    "to_thread",
                    (app.getattr("read_scan_bars")?, &self.key, &self.days, 10000),
                )
                .map(Bound::unbind)
        })?;
        let rows = io.wait(pending).await?;
        Python::with_gil(|py| {
            let result = PyDict::new(py);
            result.set_item("bars", rows)?;
            Ok(result.into_any().unbind())
        })
    }
}

#[pyfunction]
pub fn history_refresh(
    app: Py<PyAny>,
    key: Py<PyAny>,
    days: Py<PyAny>,
    started: f64,
    force: bool,
) -> ScanRequest {
    let fetch = Fetch {
        app,
        key,
        days,
        started,
    };
    ScanRequest::new(move |io| fetch.refresh(io, force))
}
#[pyfunction]
pub fn history_tail(app: Py<PyAny>, key: Py<PyAny>, days: Py<PyAny>, started: f64) -> ScanRequest {
    let fetch = Fetch {
        app,
        key,
        days,
        started,
    };
    ScanRequest::new(move |io| fetch.tail(io))
}
