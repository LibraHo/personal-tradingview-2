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
