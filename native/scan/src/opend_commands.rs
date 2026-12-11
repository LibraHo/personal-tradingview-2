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
