//! Submit once under the socket lock. Never hold the lock while waiting for a reply.
use pyo3::{
    exceptions::{PyException, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyString, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;

enum Mode {
    Async,
    Sync,
    WaitForConnection,
}

impl Mode {
    fn sync(&self) -> bool {
        !matches!(self, Self::Async)
    }
}

struct Packet<'py> {
    wire: Obj<'py>,
    protocol: Obj<'py>,
    serial: Obj<'py>,
}

enum Submission<'py> {
    RetryConnection,
    Sent(Obj<'py>),
    Rejected(Obj<'py>, Obj<'py>),
}

// SDK codecs may return generators, lists or tuples. Preserve their unpacking errors.
fn fields<'py, const N: usize>(value: &Obj<'py>) -> PyResult<[Obj<'py>; N]> {
    let mut iter = match value.try_iter() {
        Err(error)
            if error.is_instance_of::<PyTypeError>(value.py())
                && !value.get_type().hasattr("__iter__")?
                && !value.get_type().hasattr("__getitem__")? =>
        {
            return Err(PyTypeError::new_err(format!(
                "cannot unpack non-iterable {} object",
                value.get_type().qualname()?
            )));
        }
        other => other?,
    };
    let mut result = Vec::with_capacity(N);
    for index in 0..N {
        result.push(iter.next().transpose()?.ok_or_else(|| {
            PyValueError::new_err(format!(
                "not enough values to unpack (expected {N}, got {index})"
            ))
        })?);
    }
    if iter.next().transpose()?.is_some() {
        return Err(PyValueError::new_err(format!(
            "too many values to unpack (expected {N})"
        )));
    }
    Ok(result.try_into().expect("read exactly N fields"))
}

fn error_message<'py>(py: Python<'py>, error: PyErr) -> PyResult<Obj<'py>> {
    if error.is_instance_of::<PyException>(py) {
        Ok(error.value(py).str()?.into_any())
    } else {
        Err(error)
    }
}

fn submit<'py>(
    ctx: &Obj<'py>,
    sdk: &Obj<'py>,
    packet: &Packet<'py>,
    unpack: &Obj<'py>,
    mode: &Mode,
    start: Option<&Obj<'py>>,
) -> PyResult<Submission<'py>> {
    let py = ctx.py();
    let rejected =
        |msg| -> PyResult<_> { Ok(Submission::Rejected(sdk.getattr("RET_ERROR")?, msg)) };
    if !ctx
        .call_method1("can_send_proto", (&packet.protocol,))?
        .is_truthy()?
    {
        let Some(start) = start else {
            return rejected(PyString::new(py, "Context status bad").into_any());
        };
        if ctx
            .getattr("_status")?
            .eq(sdk.getattr("ContextStatus")?.getattr("CLOSED")?)?
        {
            return rejected(
                sdk.getattr("Err")?
                    .getattr("ConnectionClosed")?
                    .getattr("text")?,
            );
        }
        let timeout = ctx.getattr("_sync_query_connect_timeout")?;
        if !timeout.is_none() {
            let elapsed = sdk
                .getattr("datetime")?
                .call_method0("now")?
                .sub(start)?
                .call_method0("total_seconds")?;
            if elapsed.ge(timeout)? {
                return rejected(PyString::new(py, "Connect timeout").into_any());
            }
        }
        return Ok(Submission::RetryConnection);
    }

    let net = ctx.getattr("_net_mgr")?;
    let conn = ctx.getattr("_conn_id")?;
    let mut key = None;
    let mut request = None;
    let mut send_once = || -> PyResult<[Obj<'py>; 2]> {
        let args = PyDict::new(py);
        args.set_item("proto_id", &packet.protocol)?;
        args.set_item("serial_no", &packet.serial)?;
        let info = sdk.getattr("ProtoInfo")?.call((), Some(&args))?;
        key = Some(info.clone());
        args.set_item("req_time", sdk.getattr("time")?.call_method0("time")?)?;
        args.set_item("is_sync", mode.sync())?;
        let req = sdk.getattr("ReqInfo")?.call((), Some(&args))?;
        req.setattr("unpack_func", unpack)?;
        ctx.getattr("_req_map")?.set_item(&info, &req)?;
        request = Some(req);
        fields(&net.call_method1("send", (&conn, &packet.wire))?)
    };
    let [ret, msg] = match send_once() {
        Ok(parts) => parts,
        Err(error) => [sdk.getattr("RET_ERROR")?, error_message(py, error)?],
    };
    if ret.ne(sdk.getattr("RET_OK")?)? {
        if let Some(key) = key {
            if matches!(mode, Mode::Async) || key.is_truthy()? {
                let pending = ctx.getattr("_req_map")?;
                if matches!(mode, Mode::Sync) {
                    pending.call_method1("pop", (key,))?;
                } else {
                    pending.call_method1("pop", (key, py.None()))?;
                }
            }
        }
        return Ok(Submission::Rejected(ret, msg));
    }
    let log = format!(
        "Send: conn={} proto={} sn={}",
        ctx.call_method0("conn_str")?,
        packet.protocol,
        packet.serial
    );
    sdk.getattr("logger")?.call_method1("info", (log,))?;
    Ok(Submission::Sent(
        request.expect("successful send follows registration"),
    ))
}

#[pyfunction]
pub fn opend_query<'py>(
    ctx: &Obj<'py>,
    sdk: &Obj<'py>,
    pack: &Obj<'py>,
    unpack: &Obj<'py>,
    kwargs: &Bound<'py, PyDict>,
    kind: &str,
) -> PyResult<Obj<'py>> {
    let py = ctx.py();
    let mode = match kind {
        "async" => Mode::Async,
        "sync" => Mode::Sync,
        "connected" => Mode::WaitForConnection,
        _ => return Err(PyValueError::new_err("unknown OpenD query mode")),
    };
    let error_reply = |ret, msg| -> PyResult<Obj<'py>> {
        let mut values = vec![ret, msg];
        if mode.sync() {
            values.push(py.None().into_bound(py));
        }
        Ok(PyTuple::new(py, values)?.into_any())
    };
    let start = if matches!(mode, Mode::WaitForConnection) {
        Some(sdk.getattr("datetime")?.call_method0("now")?)
    } else {
        None
    };
    let prepare = || -> PyResult<Result<Packet<'py>, Obj<'py>>> {
        let [ret, msg, wire, protocol, serial] = fields(&pack.call((), Some(kwargs))?)?;
        if ret.ne(sdk.getattr("RET_OK")?)? {
            return Ok(Err(error_reply(ret, msg)?));
        }
        Ok(Ok(Packet {
            wire,
            protocol,
            serial,
        }))
    };
    let packet = match prepare() {
        Ok(Ok(packet)) => packet,
        Ok(Err(reply)) => return Ok(reply),
        Err(error) => return error_reply(sdk.getattr("RET_ERROR")?, error_message(py, error)?),
    };
    let request = loop {
        let lock = ctx.getattr("_lock")?;
        lock.call_method0("__enter__")?;
        let result = submit(ctx, sdk, &packet, unpack, &mode, start.as_ref());
        match &result {
            Ok(_) => {
                lock.call_method1("__exit__", (py.None(), py.None(), py.None()))?;
            }
            Err(e) => {
                lock.call_method1("__exit__", (e.get_type(py), e.value(py), e.traceback(py)))?;
            }
        }
        match result? {
            Submission::Rejected(ret, msg) => return error_reply(ret, msg),
            Submission::RetryConnection => {
                sdk.call_method1("sleep", (0.02,))?;
            }
            Submission::Sent(req) => break req,
        }
    };
    if !mode.sync() {
        return error_reply(sdk.getattr("RET_OK")?, PyString::new(py, "").into_any());
    }
    request.call_method0("wait")?;
    let err = request.getattr("err")?;
    if !err.is(&sdk.getattr("PacketErr")?.getattr("Ok")?) {
        let msg = request.getattr("msg")?;
        let detail = if msg.ne("")? {
            msg
        } else {
            err.str()?.into_any()
        };
        return error_reply(sdk.getattr("RET_ERROR")?, detail);
    }
    let response = || -> PyResult<[Obj<'py>; 3]> {
        fields(
            &request
                .getattr("unpack_func")?
                .call1((request.getattr("rsp")?,))?,
        )
    };
    match response() {
        Ok(parts) => Ok(PyTuple::new(py, parts)?.into_any()),
        Err(error) => error_reply(sdk.getattr("RET_ERROR")?, error_message(py, error)?),
    }
}
