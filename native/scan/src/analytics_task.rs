//! Coalesce in-flight market reports and preserve the preceding completed
//! report while its replacement is loading.
use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict};

#[pyfunction]
pub fn analytics_task<'py>(
    host: &Bound<'py, PyAny>,
    market: &Bound<'py, PyAny>,
    refresh: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    if !market.eq("CN")? && !market.eq("US")? {
        return Err(PyValueError::new_err("市场无效"));
    }
    let states = host.getattr("state")?;
    let tasks = host.getattr("tasks")?;
    let previous = states.call_method1("get", (market,))?;
    if !tasks.contains(market)? {
        let known = previous.is_truthy()?;
        let start = !known
            || refresh.is_truthy()?
            || clock
                .call0()?
                .sub(previous.call_method1("get", ("updated", 0))?)?
                .gt(300)?;
        if start {
            let py = host.py();
            let state = PyDict::new(py);
            state.set_item("status", "running")?;
            state.set_item("done", 0)?;
            state.set_item("total", 0)?;
            state.set_item("updated", clock.call0()?)?;
            let result = if known {
                previous.call_method1("get", ("result",))?
            } else {
                py.None().into_bound(py)
            };
            state.set_item("previous", result)?;
            states.set_item(market, state)?;
            let worker = host.getattr("service")?.getattr("launch")?;
            tasks.set_item(
                market,
                worker.call1((host.call_method1("run", (market,))?,))?,
            )?;
        }
    }
    states.get_item(market)
}

#[pyfunction]
pub fn analytics_report(
    host: Py<PyAny>,
    market: String,
    clock: Py<PyAny>,
) -> crate::scan_io::ScanRequest {
    crate::scan_io::ScanRequest::new(move |io| async move {
        let (state, job) = Python::with_gil(|py| -> PyResult<_> {
            let state = host.bind(py).getattr("state")?.get_item(&market)?.unbind();
            let method = if market == "CN" { "cn" } else { "us" };
            let job = host.call_method1(py, method, (&state,));
            Ok((state, job))
        })?;
        let result = match job {
            Ok(job) => io.wait(job).await,
            Err(err) => Err(err),
        };
        Python::with_gil(|py| {
            let state = state.bind(py);
            match result {
                Ok(data) => {
                    state.set_item("status", "completed")?;
                    state.set_item("result", data)?;
                }
                Err(err) if err.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                    state.set_item("status", "failed")?;
                    state.set_item("error", err.value(py).str()?)?;
                }
                Err(err) => return Err(err),
            }
            state.set_item("updated", clock.call0(py)?)?;
            Ok(py.None())
        })
    })
}
