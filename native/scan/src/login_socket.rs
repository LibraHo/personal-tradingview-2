use nas_market_storage::restart::{self, Status};
use pyo3::{
    prelude::*,
    types::{PyBool, PyByteArray, PyBytes, PyString},
};
use std::path::PathBuf;

#[pyfunction]
pub fn opend_restart_check(py: Python<'_>, root: PathBuf) -> Option<&'static str> {
    // Use the SQLite implementation already loaded by this Python process,
    // including when the restart check is its first native database operation.
    if crate::history::bind_sqlite(py).is_err() {
        return Some("暂时无法确认交易任务状态，未执行 OpenD 重启");
    }
    match py.allow_threads(|| {
        restart::status(&root, |data, text| {
            Python::with_gil(|py| {
                let raw = if text {
                    PyString::new(py, std::str::from_utf8(data).ok()?).into_any()
                } else {
                    PyBytes::new(py, data).into_any()
                };
                let record = py.import("json").ok()?.call_method1("loads", (raw,)).ok()?;
                record
                    .call_method1("get", ("state",))
                    .ok()?
                    .eq("WAITING")
                    .ok()
            })
        })
    }) {
        Status::Ready => None,
        Status::Orders => Some("仍有待处理订单或待补挂止损，请先处理后再重启 OpenD"),
        Status::Strategies => Some("请先停用监控策略，再重启 OpenD 登录"),
        Status::Unknown => Some("暂时无法确认交易任务状态，未执行 OpenD 重启"),
    }
}

#[cfg(unix)]
#[pyfunction]
pub fn opend_login_exchange<'py>(
    py: Python<'py>,
    path: PathBuf,
    request: &[u8],
    restart: bool,
) -> (bool, Option<Bound<'py, PyBytes>>) {
    use nas_market_trading::login_socket::{exchange, Failure};
    match py.allow_threads(|| exchange(&path, request, restart)) {
        Ok(line) => (false, Some(PyBytes::new(py, &line))),
        Err(Failure::NotConnected) => (true, None),
        Err(Failure::Unavailable) => (false, None),
    }
}

fn exception(error: &Bound<'_, PyAny>, status: u16, message: &str) -> PyErr {
    match error.call1((status, message)) {
        Ok(e) => PyErr::from_value(e),
        Err(e) => e,
    }
}
#[pyfunction]
pub fn opend_login_input(
    raw: &Bound<'_, PyByteArray>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(String, String, String)> {
    // No Python call or GIL release while reading the request buffer.
    let input = nas_market_trading::login_input::parse(unsafe { raw.as_bytes() })
        .ok_or_else(|| exception(error, 422, nas_market_trading::login_input::INVALID))?;
    Ok((input.action, input.revision, input.value))
}

#[cfg(unix)]
#[pyfunction]
pub fn opend_login_request<'py>(
    py: Python<'py>,
    path: PathBuf,
    body: &Bound<'py, PyAny>,
    error: &Bound<'py, PyAny>,
    rejected: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    const OFFLINE: &str = "OpenD 登录适配器暂不可用，请检查 OpenD 容器是否运行";
    if path.as_os_str().is_empty() {
        return Err(exception(error, 503, "此部署尚未启用 OpenD 网页登录适配器"));
    }
    let json = py.import("json")?;
    let map_offline = |e: PyErr| {
        if e.is_instance_of::<pyo3::exceptions::PyValueError>(py)
            || e.is_instance_of::<pyo3::exceptions::PyOSError>(py)
        {
            exception(error, 503, OFFLINE)
        } else {
            e
        }
    };
    let request = json
        .call_method1("dumps", (body,))
        .map_err(map_offline)?
        .extract::<String>()?
        + "\n";
    let restart = body.call_method1("get", ("action",))?.eq("restart")?;
    let (disconnected, line) = opend_login_exchange(py, path, request.as_bytes(), restart);
    let Some(line) = line else {
        if restart && disconnected {
            return Err(PyErr::from_value(
                rejected.call1(("登录适配器未连接，未执行重启，请稍后重试", true))?,
            ));
        }
        return Err(exception(error, 503, OFFLINE));
    };
    let result = json.call_method1("loads", (line,)).map_err(map_offline)?;
    if !result
        .call_method1("get", ("ok",))?
        .is(PyBool::new(py, true))
    {
        let message = result.call_method1("get", ("message", "登录状态已变化，请刷新后再试"))?;
        let not_started = result
            .call_method1("get", ("code",))?
            .eq("restart_not_started")?;
        return Err(PyErr::from_value(rejected.call1((message, not_started))?));
    }
    result.get_item("data")
}

fn recovered(state: &Bound<'_, PyAny>, result: &Bound<'_, PyAny>) -> PyResult<bool> {
    if !result
        .call_method1("get", ("process_generation", -1))?
        .gt(state.getattr("opend_restart_generation")?)?
    {
        let instance = result.call_method1("get", ("instance_id",))?;
        if !instance.is_truthy()? || instance.eq(state.getattr("opend_restart_instance")?)? {
            return Ok(false);
        }
    }
    let stage = result.call_method1("get", ("stage",))?;
    stage.hash()?;
    Ok(matches!(
        stage.extract::<String>().ok().as_deref(),
        Some("account" | "password" | "sms" | "captcha" | "ready")
    ))
}
fn locked(state: &Bound<'_, PyAny>, error: &Bound<'_, PyAny>) -> PyResult<()> {
    if state.getattr("engine")?.getattr("grant")?.is_truthy()? {
        return Err(exception(error, 409, "请先锁定交易，再重启 OpenD 登录"));
    }
    Ok(())
}

// Run again under the broker gate. An order, grant or strategy could have
// changed while the login adapter was reading its current process revision.
#[pyfunction]
pub fn opend_restart_safe(
    state: &Bound<'_, PyAny>,
    root: PathBuf,
    error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    locked(state, error)?;
    if let Some(message) = opend_restart_check(state.py(), root) {
        return Err(exception(error, 409, message));
    }
    Ok(())
}

#[pyfunction]
pub fn opend_restart_allowed(state: &Bound<'_, PyAny>, error: &Bound<'_, PyAny>) -> PyResult<()> {
    locked(state, error)?;
    if state.getattr("opend_restarting")?.is_truthy()? {
        return Err(exception(
            error,
            409,
            "OpenD 重启尚未确认完成，请先刷新状态",
        ));
    }
    Ok(())
}
#[pyfunction]
pub fn opend_restart_begin(
    state: &Bound<'_, PyAny>,
    previous: &Bound<'_, PyAny>,
    revision: &Bound<'_, PyAny>,
    check: &Bound<'_, PyAny>,
    app: &Bound<'_, PyAny>,
    root: &Bound<'_, PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if previous.call_method1("get", ("revision",))?.ne(revision)?
        || !previous
            .call_method1("get", ("retry_allowed",))?
            .is_truthy()?
    {
        return Err(exception(error, 409, "登录状态已变化，请先刷新状态"));
    }
    check.call1((app, root))?;
    state.setattr(
        "opend_restart_generation",
        previous.call_method1("get", ("process_generation", -1))?,
    )?;
    state.setattr(
        "opend_restart_instance",
        previous.call_method1("get", ("instance_id", ""))?,
    )?;
    state.setattr("opend_restarting", true)
}
#[pyfunction]
pub fn opend_restart_observed(
    state: &Bound<'_, PyAny>,
    result: &Bound<'_, PyAny>,
    ack: bool,
    error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if !ack {
        let task = state.getattr("opend_restart_task")?;
        if !state.getattr("opend_restarting")?.is_truthy()?
            || !(task.is_none() || task.call_method0("done")?.is_truthy()?)
        {
            return Ok(());
        }
    }
    if recovered(state, result)? {
        state.setattr("opend_restarting", false)?
    } else if ack {
        return Err(exception(
            error,
            409,
            "OpenD 重启尚未确认完成，交易入口保持暂停；请刷新连接状态",
        ));
    }
    Ok(())
}
