use crate::opend_positions::number;
use nas_market_opend::{accounts, order_flow, orders, positions};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
#[pyo3(signature=(environment,account,market,refresh,id=None))]
pub fn opend_orders_request(
    py: Python<'_>,
    environment: i32,
    account: u64,
    market: i32,
    refresh: bool,
    id: Option<String>,
) -> Bound<'_, PyBytes> {
    PyBytes::new(
        py,
        &orders::request(
            positions::Header {
                environment,
                account,
                market,
                japan_type: None,
            },
            refresh,
            id,
        ),
    )
}

#[pyfunction]
pub fn opend_orders_page<'py>(
    py: Python<'py>,
    data: &[u8],
) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let reply = order_flow::decode::<orders::Page>(data)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let page = match reply {
        Ok(page) => page,
        Err(msg) => return Ok((-1, msg, None)),
    };
    let rows = PyList::empty(py);
    let mut leg_type = None;
    for order in page.orders {
        let row = PyDict::new(py);
        row.set_item(
            "code",
            format!(
                "{}.{}",
                positions::security_market(order.security_market),
                order.code
            ),
        )?;
        row.set_item("stock_name", order.name)?;
        row.set_item("order_market", accounts::market(order.market.unwrap_or(0)))?;
        row.set_item("trd_side", orders::side(order.side))?;
        row.set_item("order_type", orders::order_type(order.kind))?;
        row.set_item("order_status", orders::status(order.status))?;
        row.set_item("order_id", order.id)?;
        number(&row, "qty", Some(order.quantity))?;
        number(&row, "price", Some(order.price))?;
        row.set_item("create_time", order.created)?;
        row.set_item("updated_time", order.updated)?;
        number(&row, "dealt_qty", Some(order.filled))?;
        number(&row, "dealt_avg_price", Some(order.average))?;
        row.set_item("last_err_msg", order.error)?;
        row.set_item("remark", order.remark)?;
        row.set_item("time_in_force", orders::time_in_force(order.time_in_force))?;
        if let Some(v) = order.outside_hours {
            row.set_item("fill_outside_rth", v)?
        } else {
            row.set_item("fill_outside_rth", "N/A")?
        }
        row.set_item("session", orders::session(order.session))?;
        number(&row, "aux_price", order.aux_price)?;
        row.set_item("trail_type", orders::trail_type(order.trail_type))?;
        number(&row, "trail_value", order.trail_value)?;
        number(&row, "trail_spread", order.trail_spread)?;
        row.set_item("currency", positions::currency(order.currency))?;
        row.set_item(
            "jp_acc_type",
            accounts::japan_type(order.japan_type.unwrap_or(0)),
        )?;
        row.set_item("expire_time", order.expires.as_deref().unwrap_or("N/A"))?;
        number(&row, "amount", order.amount)?;
        row.set_item("strategy_type", positions::strategy(order.strategy))?;
        let legs = PyList::empty(py);
        for component in order.legs {
            // The broker API exposes SDK ComboLeg instances, including their repr.
            if leg_type.is_none() {
                leg_type = Some(py.import("moomoo.common.constant")?.getattr("ComboLeg")?)
            }
            let leg = leg_type.as_ref().unwrap().call0()?;
            leg.setattr(
                "code",
                format!(
                    "{}.{}",
                    orders::quote_market(Some(component.security.market)),
                    component.security.code
                ),
            )?;
            leg.setattr("trd_side", orders::side(component.side))?;
            if let Some(v) = component.ratio {
                leg.setattr("qty_ratio", v)?
            } else {
                leg.setattr("qty_ratio", "N/A")?
            }
            if let Some(v) = component.position {
                leg.setattr("position_id", v)?
            } else {
                leg.setattr("position_id", "N/A")?
            }
            legs.append(leg)?;
        }
        row.set_item("combo_legs", legs)?;
        rows.append(row)?;
    }
    Ok((0, String::new(), Some(rows)))
}
