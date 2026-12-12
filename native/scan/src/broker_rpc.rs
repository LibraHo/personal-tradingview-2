//! Admission, deadlines and failure semantics of the serialized broker connection.
use crate::{scan_io::ScanRequest, settings::http_error};
use pyo3::{
    exceptions::PyTimeoutError,
    prelude::*,
    types::{PyList, PyTuple},
};

const BUSY: &str = "上一项券商操作仍在处理，请稍后刷新；不要重复下单";
const TIMEOUT: &str = "券商响应超时。若刚提交订单，请核对操作流水，系统不会自动重发。";
const UNAVAILABLE: &str = "券商暂不可用，请检查登录和网络；已提交操作请到流水核对";

#[pyclass(frozen)]
pub struct BrokerRpc {
    gate: Py<PyAny>,
    executor: Py<PyAny>,
    engine: Py<PyAny>,
    config: Py<PyAny>,
    trade_error: Py<PyAny>,
}
#[pymethods]
impl BrokerRpc {
    #[new]
    fn new(
        gate: Py<PyAny>,
        executor: Py<PyAny>,
        engine: Py<PyAny>,
        config: Py<PyAny>,
        trade_error: Py<PyAny>,
    ) -> Self {
        Self {
            gate,
            executor,
            engine,
            config,
            trade_error,
        }
    }

    fn validate_unlock(&self, py: Python<'_>, account: &str, confirm: &str) -> PyResult<()> {
        let source: String = self.config.bind(py).getattr("source_id")?.extract()?;
        nas_market_trading::gateway::validate_unlock(&source, account, confirm)
            .map_err(|(code, detail)| http_error(py, code, Some(detail)))
    }

    fn admission<'py>(&self, py: Python<'py>, method: &str) -> PyResult<Bound<'py, PyAny>> {
        if !self
            .config
            .bind(py)
            .getattr("capabilities")?
            .contains("trading")?
            && !matches!(
                method,
                "state" | "accounts" | "lock" | "preferences" | "journal"
            )
        {
            return Err(http_error(py, 503, Some("当前未启用券商交易接口")));
        }
        let acquire = self.gate.bind(py).call_method0("acquire")?;
        py.import("asyncio")?
            .call_method1("wait_for", (acquire, 0.2))
    }

    fn submit<'py>(
        &self,
        py: Python<'py>,
        method: &str,
        args: &Bound<'py, PyTuple>,
        state: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        // Check restart *after* obtaining the very same semaphore as the OpenD login bridge.
        let start = || {
            let restarting = py
                .import("builtins")?
                .call_method1("getattr", (state, "opend_restarting", false))?;
            if restarting.is_truthy()? && !matches!(method, "lock" | "state" | "preferences") {
                return Err(http_error(
                    py,
                    503,
                    Some("OpenD 正在重启登录，请在连接面板确认恢复后再操作"),
                ));
            }
            let call = PyList::empty(py);
            call.append(self.executor.bind(py))?;
            call.append(self.engine.bind(py).getattr(method)?)?;
            for arg in args.iter() {
                call.append(arg)?;
            }
            py.import("asyncio")?
                .call_method0("get_running_loop")?
                .call_method1("run_in_executor", call.to_tuple())
        };
        let result = start();
        if result.is_err() {
            self.gate.bind(py).call_method0("release")?;
        }
        result
    }

    fn waiting<'py>(
        &self,
        py: Python<'py>,
        future: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let runtime = py.import("asyncio")?;
        let protected = runtime.call_method1("shield", (future,))?;
        runtime.call_method1("wait_for", (protected, 15))
    }

    fn failure(&self, py: Python<'_>, error: &Bound<'_, PyAny>) -> PyResult<PyErr> {
        Ok(
            if error.is_instance_of::<PyTimeoutError>()
                || error.is_instance(&py.import("asyncio")?.getattr("TimeoutError")?)?
            {
                http_error(py, 504, Some(TIMEOUT))
            } else if error.is_instance(self.trade_error.bind(py))? {
                http_error(py, 400, Some(&error.str()?.to_string()))
            } else {
                http_error(py, 503, Some(UNAVAILABLE))
            },
        )
    }

    fn request(slf: Py<Self>, method: String, args: Py<PyTuple>, state: Py<PyAny>) -> ScanRequest {
        ScanRequest::new(move |io| async move {
            let admission =
                Python::with_gil(|py| slf.get().admission(py, &method).map(Bound::unbind))?;
            if let Err(err) = io.wait(admission).await {
                return Python::with_gil(|py| {
                    if err.is_instance_of::<PyTimeoutError>(py)
                        || err.is_instance(py, &py.import("asyncio")?.getattr("TimeoutError")?)
                    {
                        Err(http_error(py, 503, Some(BUSY)))
                    } else {
                        Err(err)
                    }
                });
            }
            let pending = Python::with_gil(|py| {
                let broker = slf.get();
                let future = broker.submit(py, &method, args.bind(py), state.bind(py))?;
                // Attach release to the actual worker before yielding. The caller
                // can be cancelled at any await without losing the completion hook.
                future.call_method1(
                    "add_done_callback",
                    (slf.getattr(py, "release_after_completion")?,),
                )?;
                broker.waiting(py, &future).map(Bound::unbind)
            })?;
            match io.wait(pending).await {
                Ok(result) => Ok(result),
                Err(err) => Python::with_gil(|py| {
                    let mapped = slf.get().failure(py, err.value(py).as_any())?;
                    mapped.set_cause(py, Some(err));
                    Err(mapped)
                }),
            }
        })
    }

    fn maintenance(slf: Py<Self>, rpc: Py<PyAny>, sessions: Py<PyAny>) -> ScanRequest {
        ScanRequest::new(move |io| async move {
            loop {
                let sleep = Python::with_gil(|py| {
                    py.import("asyncio")?
                        .call_method1("sleep", (5,))
                        .map(Bound::unbind)
                })?;
                io.wait(sleep).await?;
                let enabled = Python::with_gil(|py| {
                    slf.get()
                        .config
                        .bind(py)
                        .getattr("capabilities")?
                        .contains("trading")
                })?;
                if enabled {
                    let task = Python::with_gil(|py| rpc.call1(py, ("tick",)))?;
                    if let Err(e) = io.wait(task).await {
                        Python::with_gil(|py| -> PyResult<()> {
                            if e.is_instance(py, &py.import("fastapi")?.getattr("HTTPException")?) {
                                Ok(())
                            } else {
                                Err(e)
                            }
                        })?;
                    }
                }
                Python::with_gil(|py| {
                    sessions.call_method1(py, "expire", (py.import("time")?.call_method0("time")?,))
                })?;
            }
        })
    }

    fn reset_operator(&self, rpc: Py<PyAny>, state: Py<PyAny>, logout: bool) -> ScanRequest {
        ScanRequest::new(move |io| async move {
            let disarm = || {
                Python::with_gil(|py| {
                    state
                        .bind(py)
                        .getattr("strategies")?
                        .call_method0("disarm_all")
                        .map(|_| ())
                })
            };
            // Logout has already revoked the session. For a replacement login,
            // keep the old session until the broker lock succeeds.
            if logout {
                disarm()?;
            }
            let request = Python::with_gil(|py| rpc.call1(py, ("lock",)))?;
            let result = io.wait(request).await;
            if !logout {
                result?;
                disarm()?;
                return Ok(Python::with_gil(|py| py.None()));
            }
            Python::with_gil(|py| {
                let message = match result {
                    Ok(_) => "已退出并锁定交易",
                    Err(e)
                        if e.is_instance(py, &py.import("fastapi")?.getattr("HTTPException")?) =>
                    {
                        "已退出平台；券商锁定尚未确认，请在券商端检查"
                    }
                    Err(e) => return Err(e),
                };
                Ok(pyo3::types::PyString::new(py, message).into_any().unbind())
            })
        })
    }

    fn release_after_completion(&self, py: Python<'_>, future: &Bound<'_, PyAny>) -> PyResult<()> {
        let _ = future.call_method0("exception");
        self.gate.bind(py).call_method0("release")?;
        Ok(())
    }
}
