use nas_market_opend::{
    commands::{self, Packet, Request},
    order_flow,
    positions::Header,
};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
#[pyo3(signature=(connection,serial,environment,account,market,cancel,id,quantity,price,aux=None,trail_type=None,trail_value=None,trail_spread=None))]
pub fn opend_modify_request<'py>(
    py: Python<'py>,
    connection: u64,
    serial: u32,
    environment: i32,
    account: u64,
    market: i32,
    cancel: bool,
    id: String,
    quantity: f64,
    price: f64,
    aux: Option<f64>,
    trail_type: Option<i32>,
    trail_value: Option<f64>,
    trail_spread: Option<f64>,
) -> Bound<'py, PyBytes> {
    let query = commands::Modify {
        packet: Packet { connection, serial },
        header: Header {
            environment,
            account,
            market,
            japan_type: None,
        },
        legacy_id: 0,
        operation: if cancel { 2 } else { 1 },
        all: false,
        quantity: (!cancel).then_some(quantity),
        price: (!cancel).then_some(price),
        adjust: (!cancel).then_some(false),
        adjustment: (!cancel).then_some(0.0),
        id,
        aux: aux.filter(|_| !cancel),
        trail_type: trail_type.filter(|_| !cancel),
        trail_value: trail_value.filter(|_| !cancel),
        trail_spread: trail_spread.filter(|_| !cancel),
    };
    PyBytes::new(py, &Request { query }.bytes())
}
#[pyfunction]
pub fn opend_modify_page<'py>(
    py: Python<'py>,
    data: &[u8],
) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let reply = order_flow::decode::<commands::Acknowledgement>(data)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let ack = match reply {
        Ok(value) => value,
        Err(msg) => return Ok((-1, msg, None)),
    };
    let row = PyDict::new(py);
    row.set_item(
        "trd_env",
        match ack.header.and_then(|h| h.value) {
            Some(0) => "SIMULATE",
            Some(1) => "REAL",
            _ => "N/A",
        },
    )?;
    row.set_item("order_id", ack.id)?;
    Ok((0, String::new(), Some(PyList::new(py, [row])?)))
}

#[pyfunction]
#[pyo3(signature=(connection,serial,environment,account,market,japan_type,security_market,side,kind,code,quantity,price,tif,session,remark=None,aux=None,trail_type=None,trail_value=None,trail_spread=None))]
pub fn opend_place_request<'py>(
    py: Python<'py>,
    connection: u64,
    serial: u32,
    environment: i32,
    account: u64,
    market: i32,
    japan_type: i32,
    security_market: i32,
    side: i32,
    kind: i32,
    code: String,
    quantity: f64,
    price: f64,
    tif: i32,
    session: i32,
    remark: Option<String>,
    aux: Option<f64>,
    trail_type: Option<i32>,
    trail_value: Option<f64>,
    trail_spread: Option<f64>,
) -> Bound<'py, PyBytes> {
    let query = commands::Place {
        packet: Packet { connection, serial },
        header: Header {
            environment,
            account,
            market,
            japan_type: Some(japan_type),
        },
        security_market,
        side,
        kind,
        code,
        quantity,
        price,
        tif,
        session,
        remark,
        aux,
        trail_type,
        trail_value,
        trail_spread,
        adjust: false,
        adjustment: 0.0,
        outside_hours: false,
    };
    PyBytes::new(py, &Request { query }.bytes())
}
#[pyfunction]
pub fn opend_place_page(data: &[u8]) -> PyResult<(i32, String, Option<String>)> {
    let reply = order_flow::decode::<commands::Acknowledgement>(data)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(match reply {
        Ok(ack) => (0, String::new(), Some(ack.id)),
        Err(msg) => (-1, msg, None),
    })
}

#[pyfunction]
pub fn opend_placed_order<'py>(
    py: Python<'py>,
    id: &str,
    lookup: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    placed_order(py, id, |id| {
        Ok(lookup.call1((id,))?.downcast_into::<PyList>()?)
    })
}

pub(super) fn placed_order<'py>(
    py: Python<'py>,
    id: &str,
    lookup: impl Fn(&str) -> PyResult<Bound<'py, PyList>>,
) -> PyResult<Bound<'py, PyList>> {
    let row = PyDict::new(py);
    row.set_item("order_id", id)?;
    let mut source = row;
    // The command has already been acknowledged. Only the order-list read may repeat.
    for _ in 0..3 {
        let rows = lookup(id)?;
        if !rows.is_empty() {
            source = rows.get_item(0)?.downcast_into::<PyDict>()?;
            break;
        }
    }
    let out = PyDict::new(py);
    for key in [
        "code",
        "stock_name",
        "trd_side",
        "order_type",
        "order_status",
        "order_id",
        "qty",
        "price",
        "create_time",
        "updated_time",
        "dealt_qty",
        "dealt_avg_price",
        "last_err_msg",
        "remark",
        "time_in_force",
        "fill_outside_rth",
        "session",
        "aux_price",
        "trail_type",
        "trail_value",
        "trail_spread",
        "currency",
        "jp_acc_type",
    ] {
        out.set_item(key, source.get_item(key)?)?;
    }
    PyList::new(py, [out])
}

#[pyfunction]
pub fn opend_lock_request<'py>(
    py: Python<'py>,
    unlock: bool,
    password: &str,
    firm: i32,
) -> Bound<'py, PyBytes> {
    PyBytes::new(
        py,
        &nas_market_opend::trade_lock::request(unlock, password, firm),
    )
}

#[pyfunction]
pub fn opend_lock_accepted(data: &[u8]) -> PyResult<bool> {
    nas_market_opend::trade_lock::accepted(data).map_err(|e| PyValueError::new_err(e.to_string()))
}
