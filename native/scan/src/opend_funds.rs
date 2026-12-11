use crate::opend_positions::number;
use nas_market_opend::{funds, order_flow, positions};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
pub fn opend_funds_request(
    py: Python<'_>,
    environment: i32,
    account: u64,
    market: i32,
) -> Bound<'_, PyBytes> {
    PyBytes::new(
        py,
        &funds::request(positions::Header {
            environment,
            account,
            market,
            japan_type: None,
        }),
    )
}

#[pyfunction]
pub fn opend_funds_page<'py>(
    py: Python<'py>,
    data: &[u8],
) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let reply = order_flow::decode::<funds::Page>(data)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let f = match reply {
        Ok(p) => p.funds.unwrap_or_default(),
        Err(detail) => return Ok((-1, detail, None)),
    };
    let row = PyDict::new(py);
    for (key, value) in [
        ("power", Some(f.power)),
        ("max_power_short", f.max_power_short),
        ("net_cash_power", f.net_cash_power),
        ("total_assets", Some(f.total_assets)),
        ("securities_assets", f.securities_assets),
        ("fund_assets", f.fund_assets),
        ("bond_assets", f.bond_assets),
        ("cash", Some(f.cash)),
        ("market_val", Some(f.market_val)),
        ("long_mv", f.long_mv),
        ("short_mv", f.short_mv),
        ("pending_asset", f.pending_asset),
        ("interest_charged_amount", f.interest_charged_amount),
        ("frozen_cash", Some(f.frozen_cash)),
        ("avl_withdrawal_cash", f.avl_withdrawal_cash),
        ("max_withdrawal", f.max_withdrawal),
    ] {
        number(&row, key, value)?;
    }
    row.set_item("currency", positions::currency(f.currency))?;
    for (key, value) in [
        ("available_funds", f.available_funds),
        ("unrealized_pl", f.unrealized_pl),
        ("realized_pl", f.realized_pl),
    ] {
        number(&row, key, value)?;
    }
    let risk = match f.risk_level {
        Some(0) => "SAFE",
        Some(1) => "WARNING",
        Some(2) => "DANGER",
        Some(3) => "ABSOLUTE_SAFE",
        Some(4) => "OPT_DANGER",
        _ => "N/A",
    };
    row.set_item("risk_level", risk)?;
    row.set_item(
        "risk_status",
        match f.risk_status {
            Some(id @ 1..=9) => format!("LEVEL{id}"),
            _ => "N/A".into(),
        },
    )?;
    for (key, value) in [
        ("initial_margin", f.initial_margin),
        ("margin_call_margin", f.margin_call_margin),
        ("maintenance_margin", f.maintenance_margin),
    ] {
        number(&row, key, value)?;
    }
    // Currency and trading-market IDs use different namespaces. Repeated rows
    // overwrite prior values for that region, including a missing optional field.
    for (region, currency, market_id) in [
        ("hk", 1, 1),
        ("us", 2, 2),
        ("cn", 3, 4),
        ("jp", 4, 15),
        ("sg", 5, 6),
        ("au", 6, 8),
        ("ca", 7, 112),
        ("my", 8, 111),
    ] {
        let cash = f.cash_info.iter().rev().find(|v| v.currency == currency);
        let assets = f
            .market_info
            .iter()
            .rev()
            .find(|v| v.market == market_id)
            .and_then(|v| v.assets);
        let code = positions::currency(Some(currency)).to_ascii_lowercase();
        number(&row, &format!("{region}_cash"), cash.map(|v| v.cash))?;
        number(
            &row,
            &format!("{region}_avl_withdrawal_cash"),
            cash.map(|v| v.balance),
        )?;
        number(
            &row,
            &format!("{code}_net_cash_power"),
            cash.and_then(|v| v.power),
        )?;
        number(&row, &format!("{code}_assets"), assets)?;
    }
    match f.is_pdt {
        Some(v) => row.set_item("is_pdt", v)?,
        None => row.set_item("is_pdt", "N/A")?,
    }
    row.set_item("pdt_seq", f.pdt_seq.as_deref().unwrap_or("N/A"))?;
    number(&row, "beginning_dtbp", f.beginning_dtbp)?;
    number(&row, "remaining_dtbp", f.remaining_dtbp)?;
    number(&row, "dt_call_amount", f.dt_call_amount)?;
    row.set_item(
        "dt_status",
        match f.dt_status {
            Some(1) => "UNLIMITED",
            Some(2) => "EM_CALL",
            Some(3) => "DT_CALL",
            _ => "N/A",
        },
    )?;
    number(&row, "crypto_mv", f.crypto_mv)?;
    row.set_item(
        "exposure_level",
        match f.exposure_level {
            Some(1) => "NORMAL",
            Some(2) => "NEAR_LIMIT",
            Some(3) => "RESTRICTED",
            Some(4) => "SAFE",
            Some(5) => "MODERATE",
            Some(6) => "WARNING",
            Some(7) => "MARGIN_CALL",
            _ => "N/A",
        },
    )?;
    number(&row, "exposure_limit", f.exposure_limit)?;
    number(&row, "used_limit", f.used_limit)?;
    number(&row, "remaining_limit", f.remaining_limit)?;
    Ok((0, String::new(), Some(PyList::new(py, [row])?)))
}
