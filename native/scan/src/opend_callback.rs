//! Per-connection FIFO for OpenD pushes. Drop queued references outside the lock
//! and never invoke a handler while holding either the queue lock or the context lock.
use crate::python_db::with_manager;
use pyo3::{prelude::*, types::PyDict};
use std::{
    collections::VecDeque,
    sync::{Condvar, Mutex},
};

type Obj<'py> = Bound<'py, PyAny>;
struct Packet {
    ctx: Py<PyAny>,
    protocol: Py<PyAny>,
    serial: Py<PyAny>,
    response: Py<PyAny>,
}
#[derive(Default)]
struct Queue {
    closed: bool,
    packets: VecDeque<Packet>,
}
#[pyclass(frozen)]
#[derive(Default)]
pub struct OpenDCallbacks {
    queue: Mutex<Queue>,
    ready: Condvar,
}
#[pymethods]
impl OpenDCallbacks {
    #[new]
    fn new() -> Self {
        Self::default()
    }

    fn push(&self, ctx: Py<PyAny>, protocol: Py<PyAny>, serial: Py<PyAny>, response: Py<PyAny>) {
        let mut queue = self.queue.lock().unwrap();
        if !queue.closed {
            queue.packets.push_back(Packet {
                ctx,
                protocol,
                serial,
                response,
            });
            self.ready.notify_one();
        }
    }

    fn close(&self) {
        let pending = {
            let mut queue = self.queue.lock().unwrap();
            queue.closed = true;
            self.ready.notify_all();
            std::mem::take(&mut queue.packets)
        };
        drop(pending);
    }

    fn run(&self, py: Python<'_>, sdk: &Obj<'_>) -> PyResult<()> {
        let clock = sdk.getattr("time")?.getattr("time")?;
        let mut last_warning: f64 = clock.call0()?.extract()?;
        loop {
            let next = py.allow_threads(|| {
                let queue = self.queue.lock().unwrap();
                let mut queue = self
                    .ready
                    .wait_while(queue, |s| !s.closed && s.packets.is_empty())
                    .unwrap();
                queue.packets.pop_front()
            });
            let Some(packet) = next else { return Ok(()) };
            let ctx = packet.ctx.bind(py);
            let kw = PyDict::new(py);
            kw.set_item("serial_no", packet.serial.bind(py))?;
            kw.set_item("rsp_pb", packet.response.bind(py))?;
            ctx.call_method("packet_callback", (packet.protocol.bind(py),), Some(&kw))?;
            let size = self.queue.lock().unwrap().packets.len();
            if size > 1000 {
                let now: f64 = clock.call0()?.extract()?;
                if now - last_warning >= 60. {
                    sdk.getattr("logger")?.call_method1(
                        "warning",
                        (format!(
                            "Callback queue size large: conn={} size={size}",
                            ctx.call_method0("conn_str")?
                        ),),
                    )?;
                    last_warning = now;
                }
            }
        }
    }

    #[staticmethod]
    fn deliver(
        ctx: &Obj<'_>,
        sdk: &Obj<'_>,
        protocol: &Obj<'_>,
        serial: &Obj<'_>,
        response: &Obj<'_>,
    ) -> PyResult<()> {
        let handler = with_manager(&ctx.getattr("_lock")?, |_| {
            if ctx.getattr("_status")?.eq("READY")? {
                Ok(Some(ctx.getattr("_handler_ctx")?))
            } else {
                Ok(None)
            }
        })?;
        let Some(handler) = handler else {
            return Ok(());
        };
        if !handler.is_truthy()? {
            return Ok(());
        }
        let py = ctx.py();
        let logger = sdk.getattr("logger")?;
        let clock = sdk.getattr("time")?.getattr("time")?;
        let begin: f64 = clock.call0()?.extract()?;
        let call = || -> PyResult<f64> {
            logger.call_method1(
                "debug",
                (format!(
                    "Push callback: conn={} proto={protocol} sn={serial}",
                    ctx.call_method0("conn_str")?
                ),),
            )?;
            handler.call_method1("recv_func", (response, protocol))?;
            clock.call0()?.extract()
        };
        let end = match call() {
            Ok(end) => end,
            Err(err) if err.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                let kw = PyDict::new(py);
                kw.set_item(
                    "exc_info",
                    (err.get_type(py), err.value(py), err.traceback(py)),
                )?;
                logger.call_method(
                    "warning",
                    (format!(
                        "Exception in push callback: conn={} proto={protocol} sn={serial}",
                        ctx.call_method0("conn_str")?
                    ),),
                    Some(&kw),
                )?;
                begin
            }
            Err(err) => return Err(err),
        };
        let elapsed = end - begin;
        if elapsed >= ctx.getattr("_push_handler_time_warn")?.extract()? {
            let seconds = elapsed.into_pyobject(py)?;
            logger.call_method1("warning",(format!("Push callback use too much time: conn={} proto={protocol} sn={serial} time={seconds}",ctx.call_method0("conn_str")?),))?;
        }
        Ok(())
    }
}
