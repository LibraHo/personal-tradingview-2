//! Expose the native socket reactor to the SDK's synchronous waiters and event callbacks.
use nas_market_opend::socket::{Command, Event, Reactor, Sender};
use pyo3::{
    exceptions::{PyAssertionError, PyException, PyValueError},
    prelude::*,
    types::{PyByteArray, PyBytes, PyDict},
};
use std::{
    collections::HashMap,
    io,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    time::Duration,
};

type Obj<'py> = Bound<'py, PyAny>;
struct Registration {
    handler: Py<PyAny>,
    info: Py<PyAny>,
}

#[pyclass(frozen)]
pub struct OpenDSockets {
    reactor: Mutex<Reactor>,
    queue: Sender,
    sequence: AtomicUsize,
    calls: Mutex<HashMap<usize, Registration>>,
    sdk: Py<PyAny>,
}

#[pymethods]
impl OpenDSockets {
    #[new]
    fn new(sdk: Py<PyAny>) -> PyResult<Self> {
        let (queue, reactor) = Reactor::new()?;
        Ok(Self {
            reactor: Mutex::new(reactor),
            queue,
            sequence: AtomicUsize::new(1),
            calls: Mutex::default(),
            sdk,
        })
    }

    fn connect<'py>(
        &self,
        py: Python<'py>,
        addr: (String, u16),
        handler: Py<PyAny>,
        timeout: f64,
        is_encrypt: &Obj<'_>,
        is_sync: bool,
    ) -> PyResult<(i32, Obj<'py>)> {
        // Encryption is negotiated by InitConnect and applied to frames before send.
        let _ = is_encrypt;
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let timeout = Duration::try_from_secs_f64(timeout)
            .map_err(|_| PyValueError::new_err("invalid OpenD connect timeout"))?;
        let sdk = self.sdk.bind(py);
        let info = sdk.call_method1("ConnectInfo", (is_sync,))?;
        info.setattr("conn_id", id)?;
        info.setattr("start_time", sdk.getattr("time")?.call_method0("time")?)?;
        self.calls.lock().expect("connection table").insert(
            id,
            Registration {
                handler,
                info: info.clone().unbind(),
            },
        );
        if let Err(error) = self.queue.send(Command::Connect {
            id,
            host: addr.0,
            port: addr.1,
            timeout,
        }) {
            self.calls.lock().expect("connection table").remove(&id);
            return Err(error.into());
        }
        Ok((0, info))
    }
    fn send(&self, conn_id: usize, data: &Bound<'_, PyBytes>) -> PyResult<(i32, &'static str)> {
        self.queue
            .send(Command::Send(conn_id, data.as_bytes().to_vec()))?;
        Ok((0, ""))
    }
    #[pyo3(signature=(conn_id,reason=None))]
    fn close(&self, conn_id: usize, reason: Option<&Obj<'_>>) -> PyResult<()> {
        let reason = reason
            .map(|r| r.getattr("value")?.extract())
            .transpose()?
            .unwrap_or(0);
        self.queue.send(Command::Close(conn_id, reason))?;
        Ok(())
    }

    fn poll(&self, py: Python<'_>) -> PyResult<()> {
        let events = py.allow_threads(|| {
            self.reactor
                .lock()
                .map_err(|_| io::Error::other("OpenD socket reactor stopped"))?
                .poll()
        })?;
        let sdk = self.sdk.bind(py);
        let now = sdk.getattr("time")?.call_method0("time")?;
        for event in events {
            let (id, remove) = match &event {
                Event::Connected(id) | Event::Received(id, _) | Event::Tick(id) => (*id, false),
                Event::ConnectFailed(id, _)
                | Event::TimedOut(id)
                | Event::Disconnected { id, .. } => (*id, true),
            };
            let binding = {
                let mut calls = self.calls.lock().expect("connection table");
                if remove {
                    calls.remove(&id)
                } else {
                    calls.get(&id).map(|r| Registration {
                        handler: r.handler.clone_ref(py),
                        info: r.info.clone_ref(py),
                    })
                }
            };
            let Some(call) = binding else { continue };
            let info = call.info.bind(py);
            let ctx = call.handler.bind(py);
            let finish = |name: &str, msg: &str| -> PyResult<()> {
                info.call_method1(
                    "set_result",
                    (sdk.getattr("ConnectErr")?.getattr(name)?, msg),
                )?;
                ctx.call_method1("on_connect", (id, info))?;
                Ok(())
            };
            let result = (|| -> PyResult<()> {
                match event {
                    Event::Connected(_) => finish("Ok", "")?,
                    Event::TimedOut(_) => finish("Timeout", "Timeout")?,
                    Event::ConnectFailed(_, err) => {
                        let msg = socket_error(py, &err, true)?;
                        finish("Fail", &msg)?;
                    }
                    Event::Disconnected {
                        reason,
                        error,
                        connecting,
                        ..
                    } => {
                        if connecting {
                            // A local close can precede write readiness. Wake the connect waiter too.
                            info.call_method1(
                                "set_result",
                                (sdk.getattr("ConnectErr")?.getattr("CallClose")?, ""),
                            )?;
                            info.call_method0("notify_finish")?;
                        }
                        if reason != 6 {
                            let msg = error
                                .as_ref()
                                .map(|e| socket_error(py, e, false))
                                .transpose()?
                                .unwrap_or_default();
                            ctx.call_method1(
                                "on_disconnect",
                                (id, sdk.call_method1("CloseReason", (reason,))?, msg),
                            )?;
                        }
                    }
                    Event::Received(_, bytes) => {
                        ctx.call_method1("on_recv", (id, PyBytes::new(py, &bytes)))?;
                    }
                    Event::Tick(_) => {
                        ctx.call_method1("on_tick", (id, &now))?;
                    }
                }
                Ok(())
            })();
            if let Err(error) = result {
                if !error.is_instance_of::<PyException>(py) {
                    return Err(error);
                }
                // Context callbacks are independent. Do not lose queued reads or another context's reply.
                sdk.getattr("logger")?.call_method1(
                    "warning",
                    (format!(
                        "OpenD socket callback failed: conn={id} ({})",
                        error.get_type(py).name()?
                    ),),
                )?;
            }
        }
        Ok(())
    }
}

fn socket_error(py: Python<'_>, error: &io::Error, connect: bool) -> PyResult<String> {
    let Some(code) = error.raw_os_error() else {
        return Ok(error.to_string());
    };
    if connect {
        let name = py
            .import("errno")?
            .getattr("errorcode")?
            .call_method1("get", (code,))?;
        if !name.is_none() {
            return name.extract();
        }
    }
    let message = py.import("os")?.call_method1("strerror", (code,))?;
    Ok(format!("[Errno {code}] {message}"))
}

#[pyfunction]
pub fn opend_context_start(
    ctx: &Obj<'_>,
    sdk: &Obj<'_>,
    manager: &Obj<'_>,
    host: &Obj<'_>,
    port: &Obj<'_>,
    encrypt: &Obj<'_>,
    asynchronous: bool,
    ai_type: &Obj<'_>,
) -> PyResult<()> {
    let py = ctx.py();
    ctx.setattr("_OpenContextBase__host", host)?;
    ctx.setattr("_OpenContextBase__port", port)?;
    ctx.setattr(
        "_callback_executor",
        ctx.call_method0("_new_callback_executor")?,
    )?;
    ctx.setattr("_net_mgr", manager.call0()?)?;
    ctx.setattr(
        "_handler_ctx",
        Py::new(
            py,
            crate::opend_handlers::OpenDHandlers::new(
                py.import("moomoo.common.handler_context")?.as_any(),
                ctx.getattr("_is_proc_run")?.unbind(),
            )?,
        )?,
    )?;
    ctx.setattr("_lock", sdk.call_method0("RLock")?)?;
    let start = sdk.getattr("ContextStatus")?.getattr("START")?;
    ctx.setattr("_status", &start)?;
    ctx.setattr("_proc_run", true)?;
    ctx.setattr("_opend_conn_id", 0)?;
    ctx.setattr("_conn_id", 0)?;
    ctx.setattr("_keep_alive_interval", 10)?;
    for attr in ["_last_keep_alive_time", "_last_recv_time"] {
        ctx.setattr(attr, sdk.getattr("time")?.call_method0("time")?)?;
    }
    ctx.setattr("_conn_alive_timeout", 33)?;
    ctx.setattr("_auto_reconnect", true)?;
    ctx.setattr("_reconnect_timer", py.None())?;
    ctx.setattr("_reconnect_interval", 6)?;
    ctx.setattr("_sync_query_connect_timeout", py.None())?;
    ctx.setattr("_query_timeout", 12)?;
    ctx.setattr("_is_encrypt", encrypt)?;
    ctx.setattr("_ai_type", ai_type)?;
    ctx.setattr("_req_map", PyDict::new(py))?;
    ctx.setattr("_recv_buf", PyByteArray::new(py, &[]))?;
    ctx.setattr("_push_handler_time_warn", 2)?;
    if ctx.call_method0("is_encrypt")?.is_truthy()?
        && sdk.getattr("SysConfig")?.getattr("INIT_RSA_FILE")?.eq("")?
    {
        return Err(PyAssertionError::new_err(
            sdk.getattr("Err")?
                .getattr("NotSetRSAFile")?
                .getattr("text")?
                .extract::<String>()?,
        ));
    }
    if asynchronous {
        ctx.call_method1("_wait_reconnect", (0,))?;
    } else {
        loop {
            ctx.setattr("_status", &start)?;
            if ctx.call_method0("_init_connect_sync")?.eq(0)?
                || !ctx.getattr("_auto_reconnect")?.is_truthy()?
            {
                break;
            }
            sdk.call_method1("sleep", (ctx.getattr("_reconnect_interval")?,))?;
        }
    }
    Ok(())
}
