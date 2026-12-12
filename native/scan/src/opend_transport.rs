//! Connection events from the OpenD socket thread. The SDK binding holds the context lock.
use pyo3::{prelude::*, types::PyDict};

type Obj<'py> = Bound<'py, PyAny>;

#[pyclass]
pub struct OpenDTransport;

#[pymethods]
impl OpenDTransport {
    #[staticmethod]
    fn receive(ctx: &Obj<'_>, sdk: &Obj<'_>, connection: &Obj<'_>, data: &Obj<'_>) -> PyResult<()> {
        let states = sdk.getattr("ContextStatus")?;
        let status = ctx.getattr("_status")?;
        if (status.eq(states.getattr("CONNECTED")?)? || status.eq(states.getattr("READY")?)?)
            && connection.eq(ctx.getattr("_conn_id")?)?
        {
            ctx.getattr("_recv_buf")?.call_method1("extend", (data,))?;
            ctx.call_method0("_handle_recv")?;
        }
        Ok(())
    }

    #[staticmethod]
    fn tick(ctx: &Obj<'_>, sdk: &Obj<'_>, now: &Obj<'_>) -> PyResult<()> {
        if !ctx
            .getattr("_status")?
            .eq(sdk.getattr("ContextStatus")?.getattr("READY")?)?
        {
            return Ok(());
        }
        let last = ctx.getattr("_last_recv_time")?;
        if now.sub(&last)?.ge(ctx.getattr("_conn_alive_timeout")?)? {
            let message = format!(
                "Long time not recv: conn={} last_recv_time={last}",
                ctx.call_method0("conn_str")?
            );
            sdk.getattr("logger")?.call_method1("warning", (message,))?;
            let args = PyDict::new(ctx.py());
            args.set_item(
                "reason",
                sdk.getattr("CloseReason")?.getattr("KeepAliveFail")?,
            )?;
            ctx.call_method("close", (), Some(&args))?;
            return Ok(());
        }
        if now
            .sub(ctx.getattr("_last_keep_alive_time")?)?
            .ge(ctx.getattr("_keep_alive_interval")?)?
        {
            let result = ctx.call_method0("keep_alive")?;
            let (ret, message) = crate::market_data::pair(&result)?;
            if ret.ne(sdk.getattr("RET_OK")?)? {
                sdk.getattr("logger")?
                    .call_method1("warning", (format!("KeepAlive fail: {message}"),))?;
            } else {
                ctx.setattr("_last_keep_alive_time", now)?;
            }
        }
        ctx.call_method0("_check_req_timeout")?;
        Ok(())
    }

    #[staticmethod]
    fn expire(ctx: &Obj<'_>, sdk: &Obj<'_>) -> PyResult<()> {
        let now = sdk.getattr("time")?.call_method0("time")?;
        let pending = ctx.getattr("_req_map")?;
        let mut expired = Vec::new();
        for pair in pending.call_method0("items")?.try_iter()? {
            let (key, request) = pair?.extract::<(Obj<'_>, Obj<'_>)>()?;
            if now
                .sub(request.getattr("req_time")?)?
                .ge(ctx.getattr("_query_timeout")?)?
            {
                expired.push(key);
                let err = sdk.getattr("PacketErr")?.getattr("Timeout")?;
                request.setattr("err", &err)?;
                request.setattr("msg", err.str()?)?;
                let warning = format!(
                    "Recv: conn={} proto={} sn={} err=timeout",
                    ctx.call_method0("conn_str")?,
                    request.getattr("proto_id")?,
                    request.getattr("serial_no")?
                );
                sdk.getattr("logger")?.call_method1("warning", (warning,))?;
                notify(&request)?;
            }
        }
        for key in expired {
            ctx.getattr("_req_map")?.call_method1("pop", (key,))?;
        }
        Ok(())
    }

    #[staticmethod]
    fn disconnect(ctx: &Obj<'_>, err: &Obj<'_>) -> PyResult<()> {
        for pair in ctx.getattr("_req_map")?.call_method0("items")?.try_iter()? {
            let (_, request) = pair?.extract::<(Obj<'_>, Obj<'_>)>()?;
            request.setattr("err", err)?;
            request.setattr("msg", err.getattr("name")?)?;
            notify(&request)?;
        }
        ctx.getattr("_req_map")?.call_method0("clear")?;
        Ok(())
    }

    #[staticmethod]
    fn can_send(ctx: &Obj<'_>, sdk: &Obj<'_>, protocol: &Obj<'_>) -> PyResult<bool> {
        let handshake = protocol.eq(sdk.getattr("ProtoId")?.getattr("InitConnect")?)?;
        let required = if handshake { "CONNECTED" } else { "READY" };
        ctx.getattr("_status")?
            .eq(sdk.getattr("ContextStatus")?.getattr(required)?)
    }
}

fn notify(request: &Obj<'_>) -> PyResult<()> {
    if request.getattr("is_sync")?.is_truthy()? {
        request.call_method0("notify_finish")?;
    }
    Ok(())
}
