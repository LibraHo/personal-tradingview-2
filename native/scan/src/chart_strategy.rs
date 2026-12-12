//! One chart strategy evaluation. A live quote lease reuses the queue for the symbol,
//! interval and session; actionable adjusted bars additionally resolve the raw close.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PySet, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;
#[pyclass]
pub struct ChartStrategy {
    app: Py<PyAny>,
    request: Py<PyAny>,
    rules: Py<PyAny>,
    config: Py<PyAny>,
    #[pyo3(get)]
    key: Py<PyAny>,
    metadata: Py<PyAny>,
}

#[pymethods]
impl ChartStrategy {
    #[new]
    fn new<'py>(app: Obj<'py>, request: Obj<'py>, rules: Obj<'py>) -> PyResult<Self> {
        let config = rules.call_method1("validate_strategy", (request.getattr("config")?,))?;
        let key = app.call_method1(
            "validate",
            (
                config.get_item("symbol")?,
                config.get_item("period")?,
                config.get_item("mode")?,
            ),
        )?;
        let metadata = app
            .getattr("market_data")?
            .call_method1("metadata", (key.get_item(0)?, key.get_item(1)?))?;
        Ok(Self {
            app: app.unbind(),
            request: request.unbind(),
            rules: rules.unbind(),
            config: config.unbind(),
            key: key.unbind(),
            metadata: metadata.unbind(),
        })
    }
    fn lease<'py>(&self, py: Python<'py>) -> PyResult<Option<Obj<'py>>> {
        if !self.request.bind(py).getattr("lease")?.is_truthy()?
            || !self
                .metadata
                .bind(py)
                .get_item("live_supported")?
                .is_truthy()?
        {
            return Ok(None);
        }
        let app = self.app.bind(py);
        let key = self.key.bind(py);
        let leases = app.getattr("strategy_leases")?;
        if !leases.contains(key)? && leases.len()? >= 8 {
            return Err(PyValueError::new_err("策略行情最多使用 8 组股票/周期订阅"));
        }
        let options = PyDict::new(py);
        options.set_item("maxsize", 1)?;
        let default = app
            .getattr("asyncio")?
            .call_method("Queue", (), Some(&options))?;
        let queue = leases
            .call_method1("get", (key, (default, 0)))?
            .get_item(0)?;
        app.getattr("listeners")?
            .call_method1("setdefault", (key, PySet::empty(py)?))?
            .call_method1("add", (&queue,))?;
        let expiry = app.getattr("time")?.call_method0("monotonic")?.add(75)?;
        leases.set_item(key, (&queue, expiry))?;
        Ok(Some(queue))
    }
    fn release(&self, py: Python<'_>, queue: &Obj<'_>) -> PyResult<()> {
        let app = self.app.bind(py);
        let key = self.key.bind(py);
        app.getattr("listeners")?
            .call_method1("get", (key, PySet::empty(py)?))?
            .call_method1("discard", (queue,))?;
        app.getattr("strategy_leases")?
            .call_method1("pop", (key, py.None()))?;
        Ok(())
    }
    fn bars<'py>(&self, py: Python<'py>) -> PyResult<Obj<'py>> {
        let app = self.app.bind(py);
        let key = self.key.bind(py);
        let options = PyDict::new(py);
        options.set_item("limit", 5000)?;
        app.call_method(
            "bars",
            (
                key.get_item(0)?,
                key.get_item(1)?,
                key.get_item(2)?,
                app.getattr("RETENTION_DAYS")?,
            ),
            Some(&options),
        )
    }
    fn evaluate<'py>(&self, py: Python<'py>, response: &Obj<'py>) -> PyResult<Obj<'py>> {
        let opts = PyDict::new(py);
        opts.set_item(
            "python_runner",
            self.app.bind(py).getattr("run_python_indicator")?,
        )?;
        self.rules.bind(py).call_method(
            "evaluate",
            (self.config.bind(py), response.get_item("bars")?),
            Some(&opts),
        )
    }
    fn quote<'py>(
        &self,
        py: Python<'py>,
        result: &Obj<'py>,
        response: &Obj<'py>,
    ) -> PyResult<Option<Obj<'py>>> {
        let app = self.app.bind(py);
        let meta = self.metadata.bind(py);
        let key = self.key.bind(py);
        result.set_item("stale", response.get_item("stale")?)?;
        result.set_item("evaluated_at", app.getattr("time")?.call_method0("time")?)?;
        result.set_item("live", app.call_method1("stream_connected", (key,))?)?;
        result.call_method1("update", (meta,))?;
        if !self.request.bind(py).getattr("lease")?.is_truthy()?
            || !(result.get_item("buy")?.is_truthy()? || result.get_item("sell")?.is_truthy()?)
            || meta.get_item("adjustment")?.eq("none")?
        {
            return Ok(None);
        }
        result.set_item("execution_close", py.None())?;
        let feed = app
            .getattr("market_data")?
            .call_method1("for_market", (key.get_item(0)?,))?
            .getattr("provider")?;
        if !feed.getattr("adjustments")?.contains("none")? {
            return Ok(None);
        }
        let opts = PyDict::new(py);
        opts.set_item("days", 3)?;
        opts.set_item("limit", 100)?;
        Ok(Some(app.call_method(
            "actual_price_bars",
            key.downcast::<PyTuple>()?,
            Some(&opts),
        )?))
    }
    #[staticmethod]
    fn raw_close(result: &Obj<'_>, data: &Obj<'_>) -> PyResult<()> {
        if !data.get_item("stale")?.is_truthy()? {
            let py = result.py();
            let mut price = py.None().into_bound(py);
            for row in py
                .import("builtins")?
                .call_method1("reversed", (data.get_item("bars")?,))?
                .try_iter()?
            {
                let row = row?;
                if row.get_item("time")?.eq(result.get_item("bar_time")?)? {
                    price = row.get_item("close")?;
                    break;
                }
            }
            result.set_item("execution_close", price)?;
        }
        Ok(())
    }
}

fn strategy_failure(app: &Obj<'_>, error: PyErr) -> PyErr {
    use crate::settings::http_error;
    use pyo3::exceptions::{PyRuntimeError, PySyntaxError, PyTypeError};
    let py = app.py();
    if error.is_instance_of::<PyValueError>(py)
        || error.is_instance_of::<PySyntaxError>(py)
        || error.is_instance_of::<PyTypeError>(py)
    {
        return match crate::chart_indicators::formula_message(error.value(py).as_any()) {
            Ok(message) => http_error(py, 400, Some(&message)),
            Err(e) => e,
        };
    }
    let denied = app
        .getattr("QuotePermissionError")
        .is_ok_and(|kind| error.is_instance(py, &kind));
    if denied || error.is_instance_of::<PyRuntimeError>(py) {
        return http_error(
            py,
            if denied { 403 } else { 503 },
            Some(&error.value(py).to_string()),
        );
    }
    error
}

#[pyfunction]
pub fn chart_evaluation<'py>(
    app: Obj<'py>,
    request: Obj<'py>,
    rules: Obj<'py>,
) -> PyResult<crate::scan_io::ScanRequest> {
    let py = app.py();
    let strategy =
        ChartStrategy::new(app.clone(), request, rules).map_err(|e| strategy_failure(&app, e))?;
    let run = Py::new(py, strategy)?;
    let app = app.unbind();
    Ok(crate::scan_io::ScanRequest::new(move |io| async move {
        execute(&io, &run)
            .await
            .map_err(|e| Python::with_gil(|py| strategy_failure(app.bind(py), e)))
    }))
}

// Acquire the quote subscription before requesting history. Only the indicator
// evaluation consumes a worker slot. The raw-price lookup is independent of it.
async fn execute(io: &crate::scan_io::Io, run: &Py<ChartStrategy>) -> PyResult<Py<PyAny>> {
    let lease = Python::with_gil(|py| run.borrow(py).lease(py).map(|v| v.map(Bound::unbind)))?;
    if let Some(queue) = lease {
        let pending = Python::with_gil(|py| {
            let strategy = run.borrow(py);
            let app = strategy.app.bind(py);
            let subscribe = app.getattr("streams")?.getattr("subscribe")?;
            app.getattr("asyncio")?
                .call_method1("to_thread", (subscribe, &strategy.key))
                .map(Bound::unbind)
        });
        let subscribed = match pending {
            Ok(wait) => io.wait(wait).await,
            Err(e) => Err(e),
        };
        if let Err(error) = subscribed {
            Python::with_gil(|py| run.borrow(py).release(py, queue.bind(py)))?;
            return Err(error);
        }
    }
    let history = Python::with_gil(|py| run.borrow(py).bars(py).map(Bound::unbind))?;
    let response = io.wait(history).await?;
    let work = Python::with_gil(|py| {
        let strategy = run.borrow(py);
        let app = strategy.app.bind(py);
        app.call_method1(
            "limited_thread",
            (
                app.getattr("python_slots")?,
                run.bind(py).getattr("evaluate")?,
                &response,
            ),
        )
        .map(Bound::unbind)
    })?;
    let result = io.wait(work).await?;
    let raw = Python::with_gil(|py| {
        run.borrow(py)
            .quote(py, result.bind(py), response.bind(py))
            .map(|v| v.map(Bound::unbind))
    })?;
    if let Some(request) = raw {
        let snapshot = io.wait(request).await;
        Python::with_gil(|py| match snapshot {
            Ok(data) => ChartStrategy::raw_close(result.bind(py), data.bind(py)),
            Err(e) => {
                let exception = run.borrow(py).app.bind(py).getattr("HTTPException")?;
                if !e.is_instance(py, &exception) {
                    return Err(e);
                }
                result
                    .bind(py)
                    .set_item("execution_issue", e.value(py).getattr("detail")?.str()?)
            }
        })?;
    }
    Ok(result)
}
