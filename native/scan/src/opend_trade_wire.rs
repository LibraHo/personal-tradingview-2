//! Pass Rust request bytes to the active SDK session with its negotiated encoding.
use crate::opend_packet::opend_pack_quote;
use pyo3::{prelude::*, types::PyBytes};
type Obj<'py> = Bound<'py, PyAny>;
pub(super) type Frame<'py> = (i32, Obj<'py>, Obj<'py>, u32, u32);

pub(super) fn constants(py: Python<'_>) -> PyResult<Obj<'_>> {
    Ok(py.import("moomoo.common.constant")?.into_any())
}
pub(super) fn number<'py>(sdk: &Obj<'py>, kind: &str, value: &Obj<'py>) -> PyResult<Obj<'py>> {
    sdk.getattr(kind)?.call_method1("to_number", (value,))
}
pub(super) fn frame<'py>(
    method: &str,
    conn: &Obj<'py>,
    serial: u32,
    body: &Bound<'py, PyBytes>,
) -> PyResult<Frame<'py>> {
    let py = conn.py();
    let request = py
        .import(format!("moomoo.common.pb.{method}_pb2"))?
        .getattr("Request")?;
    let protocol = constants(py)?
        .getattr("ProtoId")?
        .getattr(method)?
        .extract()?;
    opend_pack_quote(
        py,
        body,
        &request,
        protocol,
        conn,
        serial,
        &py.import("moomoo.common.utils")?.into_any(),
    )
}

fn header(environment: &Obj<'_>, market: &Obj<'_>) -> PyResult<(i32, i32)> {
    let sdk = constants(environment.py())?;
    Ok((
        number(&sdk, "TrdEnv", environment)?
            .get_item(1)?
            .extract()?,
        number(&sdk, "TrdMarket", market)?.get_item(1)?.extract()?,
    ))
}

#[pyfunction]
pub fn opend_pack_accounts<'py>(
    user_id: u64,
    conn_id: &Obj<'py>,
    trd_category: &Obj<'py>,
    need_general_sec_acc: bool,
) -> PyResult<Frame<'py>> {
    let py = conn_id.py();
    let category = number(&constants(py)?, "TrdCategory", trd_category)?
        .get_item(1)?
        .extract()?;
    let body =
        crate::opend_accounts::opend_accounts_request(py, user_id, category, need_general_sec_acc);
    frame("Trd_GetAccList", conn_id, 0, &body)
}

#[pyfunction]
#[pyo3(signature=(*,environment,account,market,conn_id))]
pub fn opend_pack_positions<'py>(
    environment: &Obj<'py>,
    account: u64,
    market: &Obj<'py>,
    conn_id: &Obj<'py>,
) -> PyResult<Frame<'py>> {
    let (env, mkt) = header(environment, market)?;
    let body = crate::opend_positions::opend_positions_request(conn_id.py(), env, account, mkt);
    frame("Trd_GetPositionList", conn_id, 0, &body)
}
#[pyfunction]
#[pyo3(signature=(*,environment,account,market,interval,conn_id))]
pub fn opend_pack_fills<'py>(
    environment: &Obj<'py>,
    account: u64,
    market: &Obj<'py>,
    interval: Option<(String, String)>,
    conn_id: &Obj<'py>,
) -> PyResult<Frame<'py>> {
    let (env, mkt) = header(environment, market)?;
    let protocol = if interval.is_some() {
        "Trd_GetHistoryOrderFillList"
    } else {
        "Trd_GetOrderFillList"
    };
    let body = crate::opend_fills::opend_fills_request(conn_id.py(), env, account, mkt, interval);
    frame(protocol, conn_id, 0, &body)
}
#[pyfunction]
#[pyo3(signature=(*,environment,account,market,conn_id))]
pub fn opend_pack_funds<'py>(
    environment: &Obj<'py>,
    account: u64,
    market: &Obj<'py>,
    conn_id: &Obj<'py>,
) -> PyResult<Frame<'py>> {
    let (env, mkt) = header(environment, market)?;
    let body = crate::opend_funds::opend_funds_request(conn_id.py(), env, account, mkt);
    frame("Trd_GetFunds", conn_id, 0, &body)
}
#[pyfunction]
#[pyo3(signature=(*,environment,account,market,refresh,conn_id,order_id=None))]
pub fn opend_pack_orders<'py>(
    environment: &Obj<'py>,
    account: u64,
    market: &Obj<'py>,
    refresh: bool,
    conn_id: &Obj<'py>,
    order_id: Option<String>,
) -> PyResult<Frame<'py>> {
    let (env, mkt) = header(environment, market)?;
    let body = crate::opend_orders::opend_orders_request(
        conn_id.py(),
        env,
        account,
        mkt,
        refresh,
        order_id,
    );
    frame("Trd_GetOrderList", conn_id, 0, &body)
}
#[pyfunction]
#[pyo3(signature=(*,environment,account,market,security_market,order,code,order_id,conn_id))]
pub fn opend_pack_capacity<'py>(
    environment: &Obj<'py>,
    account: u64,
    market: &Obj<'py>,
    security_market: &Obj<'py>,
    order: &Obj<'py>,
    code: String,
    order_id: Option<String>,
    conn_id: &Obj<'py>,
) -> PyResult<Frame<'py>> {
    let py = conn_id.py();
    let sdk = constants(py)?;
    let session = number(&sdk, "Session", &order.get_item("session")?)?;
    if !session.get_item(0)?.is_truthy()? {
        return Ok((-1, session.get_item(1)?, py.None().into_bound(py), 0, 0));
    }
    let (env, mkt) = header(environment, market)?;
    let body = crate::opend_capacity::opend_capacity_request(
        py,
        env,
        account,
        mkt,
        sdk.getattr("QOT_MARKET_TO_TRD_SEC_MARKET_MAP")?
            .call_method1(
                "get",
                (number(&sdk, "Market", security_market)?.get_item(1)?, 0),
            )?
            .extract()?,
        number(
            &sdk,
            "SubAccType",
            &sdk.getattr("SubAccType")?.getattr("JP_GENERAL")?,
        )?
        .get_item(1)?
        .extract()?,
        number(&sdk, "OrderType", &order.get_item("order_type")?)?
            .get_item(1)?
            .extract()?,
        code,
        order.get_item("reference_price")?.extract()?,
        session.get_item(1)?.extract()?,
        order_id,
    );
    frame("Trd_GetMaxTrdQtys", conn_id, 0, &body)
}
