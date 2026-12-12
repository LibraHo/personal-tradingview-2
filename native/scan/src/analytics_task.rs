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
