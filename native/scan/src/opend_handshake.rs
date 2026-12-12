//! Bind the handshake codec to the SDK's clock, lock and negotiated connection table.
use nas_market_opend::handshake;
use pyo3::{
    prelude::*,
    types::{PyBytes, PyDict, PyString},
};
type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn opend_init_body(
    py: Python<'_>,
    version: i32,
    client: String,
    notify: bool,
    encrypted: bool,
    format: i32,
    ai_type: i32,
) -> Bound<'_, PyBytes> {
    PyBytes::new(
        py,
        &handshake::init_request(version, client, notify, encrypted, format, ai_type),
    )
}

#[pyfunction]
pub fn opend_keep_body(py: Python<'_>, time: i64) -> Bound<'_, PyBytes> {
    PyBytes::new(py, &handshake::keep_request(time))
}

#[pyfunction]
pub fn opend_handshake_reply<'py>(
    py: Python<'py>,
    bytes: &[u8],
    init: bool,
) -> PyResult<(i32, Obj<'py>, Obj<'py>)> {
    let data = if init {
        match handshake::init_reply(bytes) {
            Err(msg) => Err(msg),
            Ok(session) => {
                let info = PyDict::new(py);
                info.set_item("server_version", session.version)?;
                info.set_item("login_user_id", session.user)?;
                info.set_item("conn_id", session.connection)?;
                info.set_item("conn_key", session.key)?;
                info.set_item("conn_iv", session.iv)?;
                info.set_item("keep_alive_interval", session.interval)?;
                Ok(info.into_any())
            }
        }
    } else {
        match handshake::keep_reply(bytes) {
            Ok(t) => Ok(t.into_pyobject(py)?.into_any()),
            Err(m) => Err(m),
        }
    };
    Ok(match data {
        Ok(value) => (0, PyString::new(py, "").into_any(), value),
        Err(message) => (
            -1,
            PyString::new(py, &message).into_any(),
            py.None().into_bound(py),
        ),
    })
}

#[pyfunction]
pub fn opend_handshake_ready<'py>(
    ctx: &Obj<'py>,
    sdk: &Obj<'py>,
    data: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let info = sdk.call_method1("copy", (data,))?;
    info.set_item("is_encrypt", ctx.call_method0("is_encrypt")?)?;
    ctx.setattr("_opend_conn_id", info.get_item("conn_id")?)?;
    ctx.setattr(
        "_keep_alive_interval",
        info.get_item("keep_alive_interval")?.mul(4)?.div(5)?,
    )?;
    let now = sdk.getattr("time")?.call_method0("time")?;
    ctx.setattr("_last_keep_alive_time", &now)?;
    ctx.setattr("_last_recv_time", now)?;
    ctx.setattr("_status", sdk.getattr("ContextStatus")?.getattr("READY")?)?;
    sdk.getattr("FutuConnMng")?
        .call_method1("add_conn", (&info,))?;
    Ok(info)
}
