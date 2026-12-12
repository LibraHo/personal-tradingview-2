use nas_market_opend::{accounts, order_flow};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
pub fn opend_accounts_request(
    py: Python<'_>,
    user_id: u64,
    category: i32,
    general_securities: bool,
) -> Bound<'_, PyBytes> {
    PyBytes::new(
        py,
        &accounts::request(user_id, category, general_securities),
    )
}

type AccountPage<'py> = (
    i32,
    String,
    Option<(Bound<'py, PyList>, Bound<'py, PyList>)>,
);

#[pyfunction]
pub fn opend_accounts_page<'py>(
    py: Python<'py>,
    data: &[u8],
    firm: &str,
) -> PyResult<AccountPage<'py>> {
    let reply = order_flow::decode::<accounts::Page>(data)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    let page = match reply {
        Ok(page) => page,
        Err(detail) => return Ok((-1, detail, None)),
    };
    let cache = PyList::empty(py);
    let visible = PyList::empty(py);
    for account in page
        .accounts
        .iter()
        .filter(|account| account.cached_for_us(firm))
    {
        let fields = PyDict::new(py);
        fields.set_item("acc_type", account.kind_name())?;
        fields.set_item(
            "uni_card_num",
            account.universal_card.as_deref().unwrap_or("N/A"),
        )?;
        fields.set_item("card_num", account.card.as_deref().unwrap_or("N/A"))?;
        fields.set_item("security_firm", account.firm_name())?;
        fields.set_item("sim_acc_type", account.simulation_name())?;
        fields.set_item(
            "competition_acc_name",
            account.competition.as_deref().unwrap_or("N/A"),
        )?;
        fields.set_item(
            "trdmarket_auth",
            PyList::new(py, account.markets.iter().map(|&id| accounts::market(id)))?,
        )?;
        fields.set_item("acc_status", account.status_name())?;
        fields.set_item("acc_role", account.role_name())?;
        fields.set_item(
            "jp_acc_type",
            PyList::new(
                py,
                account
                    .japan_types
                    .iter()
                    .map(|&id| accounts::japan_type(id)),
            )?,
        )?;

        // The SDK checks integer account IDs in its own cache. The broker API uses
        // decimal strings and the original DataFrame's public column order.
        let cached = PyDict::new(py);
        cached.set_item("trd_env", account.environment_name())?;
        cached.set_item("acc_id", account.id)?;
        cached.update(fields.as_mapping())?;
        cache.append(cached)?;
        if account.visible() {
            let row = PyDict::new(py);
            row.set_item("acc_id", account.id.to_string())?;
            row.set_item("trd_env", account.environment_name())?;
            row.update(fields.as_mapping())?;
            visible.append(row)?;
        }
    }
    Ok((0, String::new(), Some((cache, visible))))
}

/// The context refreshes its account list for every positions query. A zero ID
/// selects the first authorized entry for the requested environment.
#[pyfunction]
pub fn opend_account_selection(
    cache: &Bound<'_, PyList>,
    account: &Bound<'_, PyAny>,
    environment: &str,
) -> PyResult<Option<(u64, String)>> {
    let first = account.eq(0)?;
    for row in cache.iter() {
        if row.get_item("trd_env")?.eq(environment)?
            && (first || row.get_item("acc_id")?.eq(account)?)
        {
            return Ok(Some((
                row.get_item("acc_id")?.extract()?,
                row.get_item("trdmarket_auth")?.get_item(0)?.extract()?,
            )));
        }
    }
    Ok(None)
}

type Obj<'py> = Bound<'py, PyAny>;

fn rejected(py: Python<'_>, detail: &str) -> PyResult<PyErr> {
    Ok(crate::order_preview::denied(
        &py.import("app.broker_provider")?
            .getattr("BrokerRejected")?,
        &detail.chars().take(600).collect::<String>(),
    ))
}

pub(super) fn checked<'py>(response: Obj<'py>) -> PyResult<Obj<'py>> {
    if response.get_item(0)?.is_truthy()? {
        return Err(rejected(
            response.py(),
            &response.get_item(1)?.str()?.to_cow()?,
        )?);
    }
    Ok(response)
}

#[pyfunction]
pub fn opend_refresh_accounts<'py>(ctx: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = ctx.py();
    let module = py.import("app.opend_accounts")?;
    let decode = py
        .import("functools")?
        .call_method1("partial", (module.getattr("_unpack")?, ctx))?;
    let query = ctx.call_method1(
        "_get_sync_query_processor",
        (module.getattr("_pack")?, decode),
    )?;
    let args = PyDict::new(py);
    args.set_item("user_id", ctx.call_method0("get_login_user_id")?)?;
    args.set_item("conn_id", ctx.call_method0("get_sync_conn_id")?)?;
    for field in ["trd_category", "need_general_sec_acc"] {
        args.set_item(
            field,
            ctx.getattr(format!("_OpenTradeContextBase__{field}"))?,
        )?;
    }
    let result = checked(query.call((), Some(&args))?)?.get_item(2)?;
    ctx.setattr("_OpenTradeContextBase__last_acc_list", result.get_item(0)?)?;
    Ok(result)
}

#[pyfunction]
pub fn opend_select_account<'py>(
    ctx: &Obj<'py>,
    account: &Obj<'py>,
    environment: &Obj<'py>,
) -> PyResult<(Obj<'py>, Obj<'py>)> {
    let py = ctx.py();
    let cache = opend_refresh_accounts(ctx)?.get_item(0)?;
    if let Some((id, market)) = opend_account_selection(
        cache.downcast::<PyList>()?,
        account,
        &environment.extract::<String>()?,
    )? {
        return Ok((
            id.into_pyobject(py)?.into_any(),
            market.into_pyobject(py)?.into_any(),
        ));
    }
    if account.is_truthy()? {
        return Err(rejected(
            py,
            &format!("ERROR. Nonexisting acc_id {account}!"),
        )?);
    }
    let kind = if environment.eq("REAL")? {
        "real"
    } else {
        "paper"
    };
    let firm = py.import("moomoo.common.constant")?.call_method1(
        "get_string_by_securityFirm",
        (ctx.getattr("_OpenTradeContextBase__security_firm")?,),
    )?;
    let name = ctx.get_type().getattr("__name__")?;
    Err(rejected(py,&format!("No available {kind} accounts with US market authority in {firm}, please check the input parameters 'security_firm' and 'filter_trdmarket' of {name}."))?)
}

#[pyfunction]
pub fn opend_authorized<'py>(
    ctx: &Obj<'py>,
    account: &Obj<'py>,
    environment: &Obj<'py>,
) -> PyResult<(Obj<'py>, Obj<'py>)> {
    // Preserve context-specific overrides. The SDK can select a different firm
    // on refresh, so always use the market from the authorized account.
    checked(ctx.call_method1("_check_trd_env", (environment,))?)?;
    if ctx
        .py()
        .import("app.opend_accounts")?
        .call_method1("supported", (ctx,))?
        .is_truthy()?
    {
        return opend_select_account(ctx, account, environment);
    }
    let reply =
        checked(ctx.call_method1("_check_acc_id_and_acc_index", (environment, account, 0))?)?;
    Ok((reply.get_item(2)?, reply.get_item(3)?.get_item(0)?))
}
