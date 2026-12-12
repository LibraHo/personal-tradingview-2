//! Consume complete frames from the SDK socket buffer, matching replies by serial number.
use crate::opend_packet::session_cipher;
use nas_market_opend::receive::{Frame, HEADER};
use pyo3::{
    exceptions::PyException,
    prelude::*,
    types::{PyBytes, PyDict, PySlice, PyString},
};
type Obj<'py> = Bound<'py, PyAny>;

fn bytes<'py>(v: &Obj<'py>) -> PyResult<Bound<'py, PyBytes>> {
    if let Ok(b) = v.downcast::<PyBytes>() {
        return Ok(b.clone());
    }
    Ok(v.py()
        .get_type::<PyBytes>()
        .call1((v,))?
        .downcast_into::<PyBytes>()?)
}

fn decode<'py>(
    frame: &Frame,
    wire: &Obj<'py>,
    conn: &Obj<'py>,
    encrypted: bool,
    sdk: &Obj<'py>,
) -> PyResult<(bool, Obj<'py>, Obj<'py>)> {
    let py = wire.py();
    let empty = PyString::new(py, "").into_any();
    let decrypt = || -> PyResult<(i32, Obj<'py>, Obj<'py>)> {
        if !encrypted {
            return Ok((0, empty.clone(), wire.clone()));
        }
        if frame.protocol
            == sdk
                .getattr("ProtoId")?
                .getattr("InitConnect")?
                .extract::<u32>()?
        {
            return Ok((
                0,
                empty.clone(),
                sdk.getattr("RsaCrypt")?.call_method1("decrypt", (wire,))?,
            ));
        }
        let manager = sdk.getattr("FutuConnMng")?;
        let method = manager.getattr("decrypt_conn_data")?;
        if let Some(data) = session_cipher(&manager, conn, &method, bytes(wire)?.as_bytes(), true)?
        {
            return Ok((0, empty.clone(), PyBytes::new(py, &data).into_any()));
        }
        method.call1((conn, wire))?.extract()
    };
    let (ret, msg, plain) = match decrypt() {
        Ok(reply) => reply,
        Err(e) if e.is_instance_of::<PyException>(py) => {
            return Ok((
                false,
                e.value(py).clone().into_any(),
                py.None().into_bound(py),
            ))
        }
        Err(e) => return Err(e),
    };
    if ret != 0 {
        return Ok((false, msg, py.None().into_bound(py)));
    }
    if !frame.matches(bytes(&plain)?.as_bytes()) {
        let error = format!(
            "proto_id:{} conn_id:{} check sha error!",
            frame.protocol, conn
        );
        return Ok((
            false,
            PyString::new(py, &error).into_any(),
            py.None().into_bound(py),
        ));
    }
    let pb = sdk.call_method1("binary2pb", (plain, frame.protocol, frame.format))?;
    Ok((!pb.is_none(), empty, pb))
}

#[pyfunction]
pub fn opend_receive(ctx: &Obj<'_>, sdk: &Obj<'_>) -> PyResult<()> {
    let py = ctx.py();
    let codec = py.import("moomoo.common.utils")?;
    loop {
        let buffer = ctx.getattr("_recv_buf")?;
        let conn = ctx.getattr("_opend_conn_id")?;
        let encrypted = ctx.call_method0("is_encrypt")?.is_truthy()?;
        let available = buffer.len()?;
        if available <= HEADER {
            return Ok(());
        }
        let head = buffer.get_item(PySlice::new(py, 0, HEADER as isize, 1))?;
        let Some(frame) = Frame::read(bytes(&head)?.as_bytes(), available) else {
            return Ok(());
        };
        let end = frame.end as isize;
        let wire = buffer.get_item(PySlice::new(py, HEADER as isize, end, 1))?;
        let (ok, msg, pb) = decode(&frame, &wire, &conn, encrypted, codec.as_any())?;
        ctx.getattr("_recv_buf")?
            .del_item(PySlice::new(py, 0, end, 1))?;
        ctx.setattr(
            "_last_recv_time",
            sdk.getattr("time")?.call_method0("time")?,
        )?;
        let err = sdk
            .getattr("PacketErr")?
            .getattr(if ok { "Ok" } else { "Invalid" })?;
        let push = sdk
            .getattr("ProtoId")?
            .call_method1("is_proto_id_push", (frame.protocol,))?
            .is_truthy()?;
        let logger = sdk.getattr("logger")?;
        let direction = if push { "Push" } else { "Recv" };
        let event = format!(
            "{direction}: conn={} proto={} sn={} err={}",
            ctx.call_method0("conn_str")?,
            frame.protocol,
            frame.serial,
            err.getattr("name")?
        );
        logger.call_method1(if push { "debug" } else { "info" }, (event,))?;
        let deliver = |name: &str| -> PyResult<()> {
            let args = PyDict::new(py);
            args.set_item("conn_id", ctx.getattr("_conn_id")?)?;
            args.set_item("proto_id", frame.protocol)?;
            args.set_item("serial_no", frame.serial)?;
            args.set_item("rsp_pb", &pb)?;
            args.set_item("err", &err)?;
            args.set_item("msg", &msg)?;
            ctx.call_method(name, (), Some(&args))?;
            Ok(())
        };
        if push {
            deliver("handle_push")?;
            continue;
        }
        let key = sdk.call_method1("ProtoInfo", (frame.protocol, frame.serial))?;
        let pending = ctx
            .getattr("_req_map")?
            .call_method1("pop", (key, py.None()))?;
        if !pending.is_truthy()? {
            let text = format!(
                "Reqinfo not found for recv package: conn={} proto={} sn={}",
                ctx.call_method0("conn_str")?,
                frame.protocol,
                frame.serial
            );
            logger.call_method1("warning", (text,))?;
        } else if pending.getattr("is_sync")?.is_truthy()? {
            pending.setattr("err", err)?;
            pending.setattr("msg", msg)?;
            pending.setattr("rsp", pb)?;
            pending.call_method0("notify_finish")?;
        } else {
            deliver("handle_packet")?;
        }
    }
}
