use crate::{opend_order_flow::label, opend_positions::number};
use nas_market_opend::{order_flow, snapshot::Security, trading_quote};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
#[pyo3(signature=(market,code,firm))]
pub fn opend_security_type_request(
    py: Python<'_>,
    market: i32,
    code: String,
    firm: Option<i32>,
) -> Bound<'_, PyBytes> {
    PyBytes::new(
        py,
        &trading_quote::static_request(Security { market, code }, firm),
    )
}
#[pyfunction]
pub fn opend_security_type<'py>(
    py: Python<'py>,
    raw: &[u8],
    kinds: &Bound<'py, PyDict>,
) -> PyResult<(i32, String, Option<Bound<'py, PyAny>>)> {
    Ok(
        match order_flow::decode::<trading_quote::StaticPage>(raw)
            .map_err(|e| PyValueError::new_err(e.to_string()))?
        {
            Ok(page) => (
                0,
                String::new(),
                page.rows
                    .first()
                    .map(|row| label(py, kinds, row.basic.kind))
                    .transpose()?,
            ),
            Err(msg) => (-1, msg, None),
        },
    )
}
#[pyfunction]
pub fn opend_ticket_quotes<'py>(
    py: Python<'py>,
    raw: &[u8],
    markets: &Bound<'py, PyDict>,
    sides: &Bound<'py, PyDict>,
) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let page = match order_flow::decode::<trading_quote::SnapshotPage>(raw)
        .map_err(|e| PyValueError::new_err(e.to_string()))?
    {
        Ok(p) => p,
        Err(msg) => return Ok((-1, msg, None)),
    };
    let code = |security: &Security| -> PyResult<String> {
        Ok(format!(
            "{}.{}",
            label(py, markets, Some(security.market))?,
            security.code
        ))
    };
    let rows = PyList::empty(py);
    for snapshot in page.rows {
        let basic = snapshot.basic;
        let row = PyDict::new(py);
        row.set_item("code", code(&basic.security)?)?;
        row.set_item("name", basic.name.as_deref().unwrap_or("N/A"))?;
        row.set_item("update_time", basic.updated)?;
        number(&row, "last_price", Some(basic.last))?;
        row.set_item("lot_size", basic.lot)?;
        number(&row, "bid_price", basic.bid)?;
        number(&row, "ask_price", basic.ask)?;
        row.set_item("option_valid", basic.kind == 8)?;
        row.set_item("option_type", label(py, sides, snapshot.terms.kind)?)?;
        if basic.kind == 5 {
            row.set_item("stock_owner", code(&snapshot.warrant.owner)?)?
        }
        if basic.kind == 8 {
            let terms = snapshot.terms;
            row.set_item("stock_owner", code(&terms.owner)?)?;
            row.set_item("strike_time", terms.expiry)?;
            number(&row, "option_strike_price", Some(terms.strike))?;
            number(&row, "option_contract_size", Some(terms.size))?;
            number(&row, "option_contract_multiplier", terms.multiplier)?;
        }
        rows.append(row)?;
    }
    Ok((0, String::new(), Some(rows)))
}

/// Apply the broker's security-type restrictions before querying market state. The
/// option chain is checked against the selected snapshot, including adjusted contracts.
#[pyfunction]
pub fn opend_ticket_quote<'py>(
    broker: &Bound<'py, PyAny>,
    symbol: &Bound<'py, PyAny>,
    bridge: &Bound<'py, PyAny>,
    stock_pattern: &Bound<'py, PyAny>,
    error: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    use crate::order_preview::{denied, get};
    broker.call_method0("ensure_quote")?;
    let ctx = broker.getattr("quote_ctx")?;
    let rows = bridge.call_method1("snapshot", (broker, &ctx, symbol))?;
    if !rows.is_truthy()? {
        return Err(denied(error, "没有行情数据"));
    }
    let row = rows.get_item(0)?;
    let types = broker.getattr("security_types")?;
    let cached_type = |code: &Bound<'py, PyAny>| {
        if !types.contains(code)? {
            let kind = bridge.call_method1("security_type", (broker, &ctx, code))?;
            types.set_item(code, kind)?;
        }
        types.get_item(code)
    };
    if get(&row, "option_valid")?.is_truthy()? {
        types.set_item(symbol, "OPTION")?;
        let owner = get(&row, "stock_owner")?;
        let owner = if owner.is_truthy()? {
            owner.str()?
        } else {
            pyo3::types::PyString::new(broker.py(), "")
        };
        if !stock_pattern
            .call_method1("fullmatch", (&owner,))?
            .is_truthy()?
        {
            return Err(denied(error, "无法确认期权标的"));
        }
        let kind = cached_type(&owner)?;
        if !kind.eq("STOCK")? && !kind.eq("ETF")? {
            return Err(denied(error, "当前仅开放股票和 ETF 期权，不支持指数期权"));
        }
        let expiry = get(&row, "strike_time")?;
        let expiry = if expiry.is_truthy()? {
            expiry.str()?
        } else {
            pyo3::types::PyString::new(broker.py(), "")
        };
        let chain = broker.call_method1("option_chain", (owner, expiry))?;
        let mut standard = broker.py().None().into_bound(broker.py());
        for entry in chain.get_item("contracts")?.try_iter()? {
            let entry = entry?;
            if entry.get_item("code")?.eq(symbol)? {
                standard = get(&entry, "option_standard_type")?;
                break;
            }
        }
        row.set_item("option_standard_type", standard)?;
    }
    let kind = cached_type(symbol)?;
    if !kind.eq("STOCK")? && !kind.eq("ETF")? && !kind.eq("OPTION")? {
        return Err(denied(error, "仅支持美股股票、ETF 和标准股票/ETF 单腿期权"));
    }
    row.set_item("stock_type", kind)?;
    row.set_item(
        "market_state",
        bridge.call_method1("market_state", (broker, &ctx, symbol))?,
    )?;
    let result = PyDict::new(broker.py());
    for key in [
        "code",
        "name",
        "last_price",
        "update_time",
        "stock_type",
        "market_state",
        "option_valid",
        "lot_size",
        "option_contract_size",
        "option_contract_multiplier",
        "option_type",
        "stock_owner",
        "strike_time",
        "option_strike_price",
        "bid_price",
        "ask_price",
        "option_standard_type",
    ] {
        result.set_item(key, get(&row, key)?)?;
    }
    Ok(result)
}
