use crate::opend_positions::number;
use nas_market_opend::{accounts, fills, order_flow, orders, positions};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
#[pyo3(signature=(environment,account,market,interval=None))]
pub fn opend_fills_request(
    py: Python<'_>,
    environment: i32,
    account: u64,
    market: i32,
    interval: Option<(String, String)>,
) -> Bound<'_, PyBytes> {
    let header = positions::Header {
        environment,
        account,
        market,
        japan_type: None,
    };
    PyBytes::new(py, &fills::request(header, interval))
}
#[pyfunction]
pub fn opend_fills_page<'py>(
    py: Python<'py>,
    raw: &[u8],
    history: bool,
) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let page = match order_flow::decode::<fills::Page>(raw)
        .map_err(|e| PyValueError::new_err(e.to_string()))?
    {
        Ok(page) => page,
        Err(msg) => return Ok((-1, msg, None)),
    };
    let rows = PyList::empty(py);
    let missing = if history { "" } else { "N/A" };
    for fill in page.fills {
        let row = PyDict::new(py);
        row.set_item(
            "code",
            format!(
                "{}.{}",
                positions::security_market(fill.security_market),
                fill.code
            ),
        )?;
        row.set_item("stock_name", fill.name)?;
        row.set_item("deal_market", accounts::market(fill.market.unwrap_or(0)))?;
        row.set_item("deal_id", fill.id)?;
        row.set_item("order_id", fill.order.as_deref().unwrap_or(missing))?;
        number(&row, "qty", Some(fill.qty))?;
        number(&row, "price", Some(fill.price))?;
        row.set_item("trd_side", orders::side(fill.side))?;
        row.set_item("create_time", fill.created)?;
        if let Some(id) = fill.broker {
            row.set_item("counter_broker_id", id)?
        } else {
            row.set_item("counter_broker_id", missing)?
        }
        row.set_item(
            "counter_broker_name",
            fill.broker_name.as_deref().unwrap_or(missing),
        )?;
        row.set_item("status", fills::status(fill.status))?;
        row.set_item("jp_acc_type", accounts::japan_type(fill.japan.unwrap_or(0)))?;
        rows.append(row)?;
    }
    Ok((0, String::new(), Some(rows)))
}
