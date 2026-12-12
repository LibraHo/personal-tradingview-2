//! A command uses the SDK's already authenticated connection. Only a confirmed
//! placement may trigger a follow-up order-list read. Never repeat a write.
use crate::{
    opend_commands as wire,
    opend_trade_wire::{constants, frame, number, Frame},
    order_preview::{denied, get},
};
use pyo3::{
    prelude::*,
    types::{PyBytes, PyDict, PyFloat, PyList, PyString},
};
type Obj<'py> = Bound<'py, PyAny>;
fn serial(py: Python<'_>) -> PyResult<u32> {
    py.import("moomoo.common.utils")?
        .call_method0("get_unique_id32")?
        .extract()
}
fn price(value: &Obj<'_>) -> PyResult<f64> {
    value.py().get_type::<PyFloat>().call1((value,))?.extract()
}

#[pyfunction]
#[pyo3(signature=(*,conn_id,body))]
pub fn opend_pack_lock<'py>(
    conn_id: &Obj<'py>,
    body: &Bound<'py, PyBytes>,
) -> PyResult<Frame<'py>> {
    frame("Trd_UnlockTrade", conn_id, 0, body)
}
#[pyfunction]
#[pyo3(signature=(*,conn_id,account,market,environment,cancel,order,trail))]
pub fn opend_pack_modify<'py>(
    conn_id: &Obj<'py>,
    account: u64,
    market: &Obj<'py>,
    environment: &Obj<'py>,
    cancel: bool,
    order: &Obj<'py>,
    trail: &Obj<'py>,
) -> PyResult<Frame<'py>> {
    let py = conn_id.py();
    let sdk = constants(py)?;
    let serial = serial(py)?;
    let optional = |key| -> PyResult<Option<f64>> {
        let v = get(order, key)?;
        if v.is_none() {
            Ok(None)
        } else {
            price(&v).map(Some)
        }
    };
    let body = wire::opend_modify_request(
        py,
        conn_id.extract()?,
        serial,
        number(&sdk, "TrdEnv", environment)?
            .get_item(1)?
            .extract()?,
        account,
        number(&sdk, "TrdMarket", market)?.get_item(1)?.extract()?,
        cancel,
        order.get_item("order_id")?.str()?.extract()?,
        price(&order.get_item("qty")?)?,
        price(&order.get_item("price")?)?,
        optional("aux_price")?,
        trail.extract()?,
        optional("trail_value")?,
        optional("trail_spread")?,
    );
    frame("Trd_ModifyOrder", conn_id, serial, &body)
}
#[pyfunction]
#[pyo3(signature=(*,conn_id,environment,account,market,security_market,order,code))]
pub fn opend_pack_place<'py>(
    conn_id: &Obj<'py>,
    environment: &Obj<'py>,
    account: u64,
    market: &Obj<'py>,
    security_market: &Obj<'py>,
    order: &Obj<'py>,
    code: String,
) -> PyResult<Frame<'py>> {
    let py = conn_id.py();
    let sdk = constants(py)?;
    let serial = serial(py)?;
    let fail = |v: Obj<'py>| (-1, v, py.None().into_bound(py), 0, 0);
    let tif = number(&sdk, "TimeInForce", &order.get_item("time_in_force")?)?;
    if !tif.get_item(0)?.is_truthy()? {
        return Ok(fail(tif.get_item(1)?));
    }
    let mut trail = get(order, "trail_type")?;
    if !trail.is_none() {
        let pair = number(&sdk, "TrailType", &trail)?;
        if !pair.get_item(0)?.is_truthy()? {
            return Ok(fail(pair.get_item(1)?));
        }
        trail = pair.get_item(1)?;
    }
    let session = number(&sdk, "Session", &order.get_item("session")?)?;
    if !session.get_item(0)?.is_truthy()? {
        return Ok(fail(session.get_item(1)?));
    }
    let encode = |kind: &str, v: &Obj<'py>| number(&sdk, kind, v)?.get_item(1)?.extract::<i32>();
    let body = wire::opend_place_request(
        py,
        conn_id.extract()?,
        serial,
        encode("TrdEnv", environment)?,
        account,
        encode("TrdMarket", market)?,
        encode(
            "SubAccType",
            &sdk.getattr("SubAccType")?.getattr("JP_GENERAL")?,
        )?,
        sdk.getattr("QOT_MARKET_TO_TRD_SEC_MARKET_MAP")?
            .call_method1(
                "get",
                (number(&sdk, "Market", security_market)?.get_item(1)?, 0),
            )?
            .extract()?,
        encode("TrdSide", &order.get_item("trd_side")?)?,
        encode("OrderType", &order.get_item("order_type")?)?,
        code,
        price(&order.get_item("qty")?)?,
        price(&order.get_item("price")?)?,
        tif.get_item(1)?.extract()?,
        session.get_item(1)?.extract()?,
        order.get_item("remark")?.extract()?,
        get(order, "aux_price")?.extract()?,
        trail.extract()?,
        get(order, "trail_value")?.extract()?,
        get(order, "trail_spread")?.extract()?,
    );
    frame("Trd_PlaceOrder", conn_id, serial, &body)
}

fn adapter(py: Python<'_>) -> PyResult<Obj<'_>> {
    Ok(py.import("app.opend_commands")?.into_any())
}
fn uncertain(detail: &Obj<'_>) -> PyResult<PyErr> {
    let message = detail
        .str()?
        .to_cow()?
        .chars()
        .take(400)
        .collect::<String>();
    Ok(denied(
        &adapter(detail.py())?.getattr("BrokerUncertain")?,
        &message,
    ))
}
fn authorize<'py>(ctx: &Obj<'py>, order: &Obj<'py>) -> PyResult<(Obj<'py>, Obj<'py>)> {
    let py = ctx.py();
    let app = adapter(py)?;
    let result = crate::opend_accounts::opend_authorized(
        ctx,
        &order.get_item("acc_id")?,
        &order.get_item("trd_env")?,
    );
    match result {
        Ok(v) => Ok(v),
        Err(e) if e.is_instance(py, &app.getattr("BrokerRejected")?) => {
            let err = uncertain(e.value(py))?;
            err.set_cause(py, Some(e));
            Err(err)
        }
        Err(e) => Err(e),
    }
}
fn exchange<'py>(ctx: &Obj<'py>, action: &str, args: &Bound<'py, PyDict>) -> PyResult<Obj<'py>> {
    let module = adapter(ctx.py())?;
    let query = ctx.call_method1(
        "_get_sync_query_processor",
        (
            module.getattr(format!("_pack_{action}"))?,
            module.getattr(format!("_unpack_{action}"))?,
        ),
    )?;
    args.set_item("conn_id", ctx.call_method0("get_sync_conn_id")?)?;
    query.call((), Some(args))
}

#[pyfunction]
#[pyo3(signature=(ctx,password,unlock))]
pub fn opend_set_lock(ctx: &Obj<'_>, password: &Obj<'_>, unlock: bool) -> PyResult<bool> {
    let py = ctx.py();
    if unlock {
        if ctx
            .call_method1("_check_trd_env", ("REAL",))?
            .get_item(0)?
            .is_truthy()?
        {
            return Ok(true);
        }
        if password.is_none() {
            return Ok(false);
        }
    }
    let app = adapter(py)?;
    let accounts = app.getattr("opend_accounts")?;
    if !ctx
        .getattr("_OpenTradeContextBase__last_acc_list")?
        .is_truthy()?
        && accounts.call_method1("supported", (ctx,))?.is_truthy()?
    {
        if let Err(e) = accounts.call_method1("accounts", (ctx,)) {
            if e.is_instance(py, &app.getattr("BrokerRejected")?) {
                return Ok(false);
            }
            return Err(e);
        }
        if !ctx
            .call_method1("_get_default_acc_id", ("REAL",))?
            .is_truthy()?
        {
            return Ok(false);
        }
    } else if ctx
        .call_method1("_check_acc_id", ("REAL", 0))?
        .get_item(0)?
        .is_truthy()?
    {
        return Ok(false);
    }
    let firm = number(
        &constants(py)?,
        "SecurityFirm",
        &ctx.getattr("_OpenTradeContextBase__security_firm")?,
    )?
    .get_item(1)?
    .extract()?;
    let secret = if unlock {
        password.str()?
    } else {
        PyString::new(py, "")
    };
    let args = PyDict::new(py);
    args.set_item(
        "body",
        wire::opend_lock_request(py, unlock, &secret.to_cow()?, firm),
    )?;
    if exchange(ctx, "lock", &args)?.get_item(0)?.is_truthy()? {
        return Ok(false);
    }
    if unlock {
        ctx.setattr("_ctx_unlock", (password, py.None()))?;
        ctx.call_method0("_OpenTradeContextBase__check_acc_sub_push")?;
    } else {
        ctx.setattr("_ctx_unlock", py.None())?
    }
    Ok(true)
}

fn acknowledged<'py>(reply: Obj<'py>) -> PyResult<Obj<'py>> {
    if reply.get_item(0)?.is_truthy()? {
        return Err(uncertain(&reply.get_item(1)?)?);
    }
    reply.get_item(2)
}
#[pyfunction]
pub fn opend_submit_modify<'py>(
    ctx: &Obj<'py>,
    order: &Obj<'py>,
    cancel: bool,
) -> PyResult<Obj<'py>> {
    let py = ctx.py();
    let (account, market) = authorize(ctx, order)?;
    if !order.get_item("order_id")?.is_truthy()? {
        return Err(denied(
            &adapter(py)?.getattr("BrokerUncertain")?,
            "ERROR. the type of order_id param is wrong ",
        ));
    }
    let mut trail = get(order, "trail_type")?;
    if !trail.is_none() {
        let pair = number(&constants(py)?, "TrailType", &trail)?;
        if !pair.get_item(0)?.is_truthy()? {
            return Err(denied(
                &adapter(py)?.getattr("BrokerUncertain")?,
                "ERROR. the type of trail_type param is wrong ",
            ));
        }
        trail = pair.get_item(1)?;
    }
    let args = PyDict::new(py);
    args.set_item("account", account)?;
    args.set_item("market", market)?;
    args.set_item("environment", order.get_item("trd_env")?)?;
    args.set_item("cancel", cancel)?;
    args.set_item("order", order)?;
    args.set_item("trail", trail)?;
    acknowledged(exchange(ctx, "modify", &args)?)
}
#[pyfunction]
pub fn opend_submit_place<'py>(ctx: &Obj<'py>, order: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
    let py = ctx.py();
    let (account, authorized) = authorize(ctx, order)?;
    let environment = order.get_item("trd_env")?;
    let split = ctx.call_method1("_split_stock_code", (order.get_item("code")?,))?;
    let detail = split.get_item(1)?;
    if split.get_item(0)?.is_truthy()? {
        return Err(uncertain(&detail)?);
    }
    let remark = order.get_item("remark")?;
    if !remark.is_none() {
        let err = py.import("moomoo.common.err")?;
        if !remark.is_instance_of::<PyString>() {
            return Err(uncertain(
                &err.call_method1("make_wrong_type_msg", ("remark", "str"))?,
            )?);
        }
        if remark.call_method1("encode", ("utf-8",))?.len()? > 64 {
            return Err(uncertain(&err.call_method1(
                "make_wrong_value_msg_utf8_len_le",
                ("remark", 64),
            )?)?);
        }
    }
    let security = detail.get_item(0)?;
    let market = ctx.call_method1(
        "_get_trd_market_from_market",
        (
            &security,
            &environment,
            ctx.getattr("_OpenTradeContextBase__trd_category")?,
        ),
    )?;
    let args = PyDict::new(py);
    args.set_item("account", &account)?;
    args.set_item("market", market)?;
    args.set_item("environment", &environment)?;
    args.set_item("security_market", security)?;
    args.set_item("code", detail.get_item(1)?)?;
    args.set_item("order", order)?;
    let id = acknowledged(exchange(ctx, "place", &args)?)?;
    let app = adapter(py)?;
    let rejected = app.getattr("BrokerRejected")?;
    wire::placed_order(py, &id.extract::<String>()?, |key| {
        match crate::opend_portfolio::opend_selected_orders(
            ctx,
            &account,
            &environment,
            &authorized,
            false,
            Some(key),
        ) {
            Ok(rows) => Ok(rows.downcast_into::<PyList>()?),
            Err(e) if e.is_instance(py, &rejected) => Ok(PyList::empty(py)),
            Err(e) => Err(e),
        }
    })
}
