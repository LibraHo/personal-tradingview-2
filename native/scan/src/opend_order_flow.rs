use nas_market_opend::{order_flow, snapshot::Security};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
#[pyo3(signature=(market,code,count,firm))]
pub fn opend_flow_request<'py>(
    py: Python<'py>,
    market: i32,
    code: String,
    count: Option<i32>,
    firm: Option<i32>,
) -> Bound<'py, PyBytes> {
    PyBytes::new(
        py,
        &order_flow::request(Security { market, code }, count, firm),
    )
}

type Reply<'py> = (i32, String, Bound<'py, PyAny>);

pub(super) fn label<'py>(
    py: Python<'py>,
    labels: &Bound<'py, PyDict>,
    id: Option<i32>,
) -> PyResult<Bound<'py, PyAny>> {
    if let Some(id) = id {
        if let Some(value) = labels.get_item(id)? {
            return Ok(value);
        }
    }
    Ok("N/A".into_pyobject(py)?.into_any())
}

#[pyfunction]
pub fn opend_book_page<'py>(
    py: Python<'py>,
    data: &[u8],
    markets: &Bound<'py, PyDict>,
    kinds: &Bound<'py, PyDict>,
) -> PyResult<Reply<'py>> {
    let book = match order_flow::decode::<order_flow::Book>(data)
        .map_err(|e| PyValueError::new_err(e.to_string()))?
    {
        Ok(page) => page,
        Err(detail) => return Ok((-1, detail, PyList::empty(py).into_any())),
    };
    let out = PyDict::new(py);
    let security = book.security.unwrap_or_default();
    let market = label(py, markets, Some(security.market))?.extract::<String>()?;
    out.set_item("code", format!("{market}.{}", security.code))?;
    out.set_item("name", book.name.as_deref().unwrap_or("N/A"))?;
    out.set_item("svr_recv_time_bid", book.bid_time)?;
    out.set_item("svr_recv_time_ask", book.ask_time)?;
    if book.kind.is_some() {
        out.set_item("order_book_type", label(py, kinds, book.kind)?)?;
    }
    for (side, levels) in [("Bid", book.bids), ("Ask", book.asks)] {
        let rows = PyList::empty(py);
        for level in levels {
            let orders = PyDict::new(py);
            for order in level.orders {
                orders.set_item(order.id, order.volume)?;
            }
            let volume = match level.fractional_volume {
                Some(value) => value.into_pyobject(py)?.into_any(),
                None => level.volume.into_pyobject(py)?.into_any(),
            };
            rows.append((level.price, volume, level.count, orders))?;
        }
        out.set_item(side, rows)?;
    }
    Ok((0, String::new(), out.into_any()))
}

#[pyfunction]
pub fn opend_ticker_page<'py>(
    py: Python<'py>,
    data: &[u8],
    directions: &Bound<'py, PyDict>,
    kinds: &Bound<'py, PyDict>,
) -> PyResult<Reply<'py>> {
    let page = match order_flow::decode::<order_flow::Trades>(data)
        .map_err(|e| PyValueError::new_err(e.to_string()))?
    {
        Ok(page) => page,
        Err(detail) => return Ok((-1, detail, py.None().into_bound(py))),
    };
    let out = PyList::empty(py);
    for tick in page.ticks {
        let volume = tick.fractional_volume.unwrap_or(tick.volume as f64);
        if !tick.price.is_finite() || tick.price <= 0.0 || !volume.is_finite() || volume <= 0.0 {
            continue;
        }
        let row = PyDict::new(py);
        row.set_item("sequence", tick.sequence.to_string())?;
        row.set_item("time", tick.time)?;
        row.set_item("price", tick.price)?;
        row.set_item("volume", volume)?;
        row.set_item("direction", label(py, directions, tick.direction)?)?;
        row.set_item(
            "turnover",
            tick.turnover.is_finite().then_some(tick.turnover),
        )?;
        row.set_item("type", label(py, kinds, tick.kind)?)?;
        out.append(row)?;
    }
    Ok((0, String::new(), out.into_any()))
}

#[pyfunction]
pub fn opend_state_page<'py>(
    py: Python<'py>,
    data: &[u8],
    states: &Bound<'py, PyDict>,
) -> PyResult<Reply<'py>> {
    let page = match order_flow::decode::<order_flow::MarketStates>(data)
        .map_err(|e| PyValueError::new_err(e.to_string()))?
    {
        Ok(page) => page,
        Err(detail) => return Ok((-1, detail, py.None().into_bound(py))),
    };
    // Both consumers request one symbol and use the first returned row.
    let value = match page.items.first() {
        Some(info) => label(py, states, info.state)?,
        None => py.None().into_bound(py),
    };
    Ok((0, String::new(), value))
}
