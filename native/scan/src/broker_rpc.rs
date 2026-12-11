//! Admission, deadlines and failure semantics of the serialized broker connection.
use crate::settings::http_error;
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

    fn busy(&self, py: Python<'_>) -> PyErr {
        http_error(py, 503, Some(BUSY))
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

    fn finish(slf: Bound<'_, Self>, future: &Bound<'_, PyAny>) -> PyResult<()> {
        if future.call_method0("done")?.is_truthy()? {
            slf.get().gate.bind(slf.py()).call_method0("release")?;
        } else {
            // Client disconnects and RPC timeouts must not admit another operation
            // while the worker is still using the broker connection.
            future.call_method1(
                "add_done_callback",
                (slf.getattr("release_after_completion")?,),
            )?;
        }
        Ok(())
    }

    fn release_after_completion(&self, py: Python<'_>, future: &Bound<'_, PyAny>) -> PyResult<()> {
        let _ = future.call_method0("exception");
        self.gate.bind(py).call_method0("release")?;
        Ok(())
    }
}
