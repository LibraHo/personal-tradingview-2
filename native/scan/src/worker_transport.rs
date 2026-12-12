//! Framing for private market and broker sockets. The event loop owns the
//! stream and backpressure. No public client can select a worker function.
use nas_market_trading::worker_protocol::{float, request_size, subscription};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBool, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple},
};
use std::io::Write;

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
fn worker_size(header: [u8; 4]) -> Option<usize> {
    request_size(header)
}

// Decode the envelope before dispatching. Preserve the host's exact integer
// range and object key ordering for payloads used in idempotency checks.
#[pyfunction]
fn worker_call<'py>(dispatch: &Obj<'py>, payload: &[u8]) -> PyResult<Obj<'py>> {
    let (method, args): (String, &serde_json::value::RawValue) = serde_json::from_slice(payload)
        .map_err(|_| PyValueError::new_err("invalid worker request"))?;
    if !args.get().starts_with('[') {
        return Err(PyValueError::new_err("invalid worker arguments"));
    }
    let args = dispatch
        .py()
        .import("json")?
        .call_method1("loads", (args.get(),))?;
    dispatch.call1((method, args))
}

// Fast path for plain market data. Leave model classes, non-string keys,
// dates and custom encoders to the adapter that owns their representation.
fn encode(out: &mut Vec<u8>, value: &Obj<'_>, depth: usize, http: bool) -> Option<()> {
    if depth >= 128 {
        return None;
    }
    if value.is_none() {
        out.extend_from_slice(b"null");
    } else if let Ok(b) = value.downcast_exact::<PyBool>() {
        out.extend_from_slice(if b.is_true() { b"true" } else { b"false" });
    } else if let Ok(s) = value.downcast_exact::<PyString>() {
        serde_json::to_writer(out, &*s.to_cow().ok()?).ok()?;
    } else if let Ok(n) = value.downcast_exact::<PyFloat>() {
        out.extend_from_slice(float(n.value())?.as_bytes());
    } else if value.is_exact_instance_of::<PyInt>() {
        if let Ok(n) = value.extract::<i64>() {
            write!(out, "{n}").ok()?;
        } else {
            out.extend_from_slice(value.str().ok()?.to_cow().ok()?.as_bytes());
        }
    } else if let Ok(dict) = value.downcast_exact::<PyDict>() {
        out.push(b'{');
        let mut first = true;
        for (k, v) in dict.iter() {
            let name = k.downcast_exact::<PyString>().ok()?.to_cow().ok()?;
            if http && name.starts_with("_sa") {
                continue;
            }
            if !first {
                out.push(b',');
            }
            first = false;
            serde_json::to_writer(&mut *out, &*name).ok()?;
            out.push(b':');
            encode(out, &v, depth + 1, http)?;
        }
        out.push(b'}');
    } else if value.is_exact_instance_of::<PyList>() || value.is_exact_instance_of::<PyTuple>() {
        out.push(b'[');
        for (i, v) in value.try_iter().ok()?.enumerate() {
            if i != 0 {
                out.push(b',');
            }
            encode(out, &v.ok()?, depth + 1, http)?;
        }
        out.push(b']');
    } else {
        return None;
    }
    Some(())
}

#[pyfunction]
fn worker_reply<'py>(value: &Obj<'py>, error: bool) -> PyResult<Bound<'py, PyBytes>> {
    let py = value.py();
    let mut frame = Vec::with_capacity(512);
    frame.extend_from_slice(&200u16.to_be_bytes());
    if error || encode(&mut frame, value, 0, true).is_none() {
        let response = py.import("starlette.responses")?.getattr("JSONResponse")?;
        let reply = if error {
            let body = PyDict::new(py);
            body.set_item("detail", value.getattr("detail")?)?;
            response.call1((body, value.getattr("status_code")?))?
        } else if value.is_instance(&response)? {
            value.clone()
        } else {
            let data = py
                .import("fastapi.encoders")?
                .call_method1("jsonable_encoder", (value,))?;
            response.call1((data,))?
        };
        let status: u16 = reply.getattr("status_code")?.extract()?;
        frame.clear();
        frame.extend_from_slice(&status.to_be_bytes());
        frame.extend_from_slice(reply.getattr("body")?.downcast::<PyBytes>()?.as_bytes());
    }
    Ok(PyBytes::new(py, &frame))
}

#[pyclass(frozen)]
struct ProviderPipe {
    writer: Py<PyAny>,
    #[pyo3(get)]
    query_params: Py<PyDict>,
}

impl ProviderPipe {
    fn send<'py>(&self, py: Python<'py>, bytes: &[u8]) -> PyResult<Obj<'py>> {
        let writer = self.writer.bind(py);
        writer.call_method1("write", (PyBytes::new(py, bytes),))?;
        writer.call_method0("drain")
    }
}

#[pymethods]
impl ProviderPipe {
    #[new]
    fn new(py: Python<'_>, writer: Py<PyAny>, payload: &[u8]) -> PyResult<Self> {
        let fields = subscription(payload)
            .ok_or_else(|| PyValueError::new_err("invalid quote subscription"))?;
        let params = PyDict::new(py);
        for (key, value) in ["symbol", "period", "mode"].into_iter().zip(fields) {
            params.set_item(key, value)?;
        }
        Ok(Self {
            writer,
            query_params: params.unbind(),
        })
    }

    fn accept<'py>(&self, py: Python<'py>) -> PyResult<Obj<'py>> {
        self.send(py, b"A\n")
    }

    fn send_json<'py>(&self, py: Python<'py>, message: &Obj<'py>) -> PyResult<Obj<'py>> {
        let mut frame = vec![b'M'];
        if encode(&mut frame, message, 0, false).is_none() {
            frame.truncate(1);
            let options = PyDict::new(py);
            options.set_item("ensure_ascii", false)?;
            options.set_item("separators", (",", ":"))?;
            let data = py
                .import("json")?
                .call_method("dumps", (message,), Some(&options))?;
            frame.extend_from_slice(data.extract::<String>()?.as_bytes());
        }
        frame.push(b'\n');
        self.send(py, &frame)
    }

    fn close<'py>(&self, py: Python<'py>, code: u16) -> PyResult<Obj<'py>> {
        self.send(py, format!("C{code}\n").as_bytes())
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<ProviderPipe>()?;
    module.add_function(wrap_pyfunction!(worker_size, module)?)?;
    module.add_function(wrap_pyfunction!(worker_call, module)?)?;
    module.add_function(wrap_pyfunction!(worker_reply, module)?)
}
