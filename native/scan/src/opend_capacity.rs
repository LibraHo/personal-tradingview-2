use crate::opend_positions::number;
use nas_market_opend::{capacity, order_flow, orders, positions::Header};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict},
};

#[pyfunction]
#[pyo3(signature=(environment,account,market,security_market,japan_type,kind,code,price,session,order_id=None))]
pub fn opend_capacity_request<'py>(
    py: Python<'py>,
    environment: i32,
    account: u64,
    market: i32,
    security_market: i32,
    japan_type: i32,
    kind: i32,
    code: String,
    price: f64,
    session: i32,
    order_id: Option<String>,
) -> Bound<'py, PyBytes> {
    let query = capacity::Query {
        header: Header {
            environment,
            account,
            market,
            japan_type: Some(japan_type),
        },
        security_market,
        kind,
        code,
        price,
        adjust: false,
        session,
        order_id,
    };
    PyBytes::new(py, &query.request())
}

#[pyfunction]
pub fn opend_capacity_page<'py>(
    py: Python<'py>,
    data: &[u8],
) -> PyResult<(i32, String, Option<Bound<'py, PyDict>>)> {
    let reply = order_flow::decode::<capacity::Page>(data)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let limits = match reply {
        Ok(page) => page.limits.unwrap_or_default(),
        Err(error) => return Ok((-1, error, None)),
    };
    let row = PyDict::new(py);
    for (key, v) in [
        ("max_cash_buy", Some(limits.cash_buy)),
        ("max_cash_and_margin_buy", limits.margin_buy),
        ("max_position_sell", Some(limits.position_sell)),
        ("max_sell_short", limits.sell_short),
        ("max_buy_back", limits.buy_back),
        ("long_required_im", limits.long_margin),
        ("short_required_im", limits.short_margin),
    ] {
        number(&row, key, v)?
    }
    row.set_item("session", orders::session(limits.session))?;
    Ok((0, String::new(), Some(row)))
}
