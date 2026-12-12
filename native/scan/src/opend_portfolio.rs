//! Read-only broker queries. Always obtain the market from account selection;
//! recheck the SDK's account cache before looking up a submitted order.
use crate::opend_accounts::{checked, opend_authorized};
use pyo3::{
    prelude::*,
    types::{PyDict, PyInt, PyTuple},
};
type Obj<'py> = Bound<'py, PyAny>;

fn read<'py>(
    ctx: &Obj<'py>,
    account: &Obj<'py>,
    environment: &Obj<'py>,
    market: &Obj<'py>,
    kind: &str,
    options: &Bound<'py, PyDict>,
) -> PyResult<Obj<'py>> {
    let py = ctx.py();
    let adapter = py.import("app.opend_portfolio")?;
    let unpack = adapter.getattr(format!("_unpack_{kind}"))?;
    let pack = adapter.getattr(if kind == "history" {
        "_pack_fills".to_owned()
    } else {
        format!("_pack_{kind}")
    })?;
    let query = ctx.call_method1("_get_sync_query_processor", (pack, unpack))?;
    options.set_item("account", account)?;
    options.set_item("environment", environment)?;
    options.set_item("market", market)?;
    options.set_item("conn_id", ctx.call_method0("get_sync_conn_id")?)?;
    checked(query.call((), Some(options))?)?.get_item(2)
}

#[pyfunction]
pub fn opend_read_positions<'py>(
    ctx: &Obj<'py>,
    account: &Obj<'py>,
    environment: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let (account, market) = opend_authorized(ctx, account, environment)?;
    read(
        ctx,
        &account,
        environment,
        &market,
        "positions",
        &PyDict::new(ctx.py()),
    )
}
#[pyfunction]
pub fn opend_read_funds<'py>(
    ctx: &Obj<'py>,
    account: &Obj<'py>,
    environment: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let (account, market) = opend_authorized(ctx, account, environment)?;
    read(
        ctx,
        &account,
        environment,
        &market,
        "funds",
        &PyDict::new(ctx.py()),
    )
}
#[pyfunction]
#[pyo3(signature=(ctx,account,environment,interval=None))]
pub fn opend_read_fills<'py>(
    ctx: &Obj<'py>,
    account: &Obj<'py>,
    environment: &Obj<'py>,
    interval: Option<&Obj<'py>>,
) -> PyResult<Obj<'py>> {
    let (account, market) = opend_authorized(ctx, account, environment)?;
    let py = ctx.py();
    let args = PyDict::new(py);
    let kind = if let Some(interval) = interval {
        let mut fields = interval.try_iter()?.collect::<PyResult<Vec<_>>>()?;
        fields.push(90_i32.into_pyobject(py)?.into_any());
        let range = checked(
            py.import("moomoo.common.utils")?
                .call_method1("normalize_start_end_date", PyTuple::new(py, fields)?)?,
        )?;
        let day = |index: usize| -> PyResult<Obj<'py>> {
            let value = range.get_item(index)?;
            Ok(if value.is_truthy()? {
                value
            } else {
                "".into_pyobject(py)?.into_any()
            })
        };
        args.set_item("interval", (day(2)?, day(3)?))?;
        "history"
    } else {
        args.set_item("interval", py.None())?;
        "fills"
    };
    read(ctx, &account, environment, &market, kind, &args)
}
#[pyfunction]
#[pyo3(signature=(ctx,account,environment,market,refresh,order_id=None))]
pub fn opend_selected_orders<'py>(
    ctx: &Obj<'py>,
    account: &Obj<'py>,
    environment: &Obj<'py>,
    market: &Obj<'py>,
    refresh: bool,
    order_id: Option<&str>,
) -> PyResult<Obj<'py>> {
    checked(ctx.call_method1("_check_trd_env", (environment,))?)?;
    let account =
        checked(ctx.call_method1("_check_acc_id", (environment, account))?)?.get_item(2)?;
    let args = PyDict::new(ctx.py());
    args.set_item("refresh", refresh)?;
    args.set_item("order_id", order_id)?;
    read(ctx, &account, environment, market, "orders", &args)
}
#[pyfunction]
pub fn opend_read_orders<'py>(
    ctx: &Obj<'py>,
    account: &Obj<'py>,
    environment: &Obj<'py>,
    refresh: bool,
) -> PyResult<Obj<'py>> {
    let (account, market) = opend_authorized(ctx, account, environment)?;
    opend_selected_orders(ctx, &account, environment, &market, refresh, None)
}
#[pyfunction]
#[pyo3(signature=(ctx,order,order_id))]
pub fn opend_read_capacity<'py>(
    ctx: &Obj<'py>,
    order: &Obj<'py>,
    order_id: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = ctx.py();
    let environment = order.get_item("env")?;
    let id = py.get_type::<PyInt>().call1((order.get_item("acc_id")?,))?;
    let (account, _) = opend_authorized(ctx, &id, &environment)?;
    let detail =
        checked(ctx.call_method1("_split_stock_code", (order.get_item("code")?,))?)?.get_item(1)?;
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
    args.set_item("security_market", security)?;
    args.set_item("code", detail.get_item(1)?)?;
    args.set_item("order", order)?;
    args.set_item("order_id", order_id)?;
    read(ctx, &account, &environment, &market, "capacity", &args)
}
