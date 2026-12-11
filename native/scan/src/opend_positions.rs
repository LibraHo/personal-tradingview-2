use nas_market_opend::{accounts, order_flow, positions};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
pub fn opend_positions_request(
    py: Python<'_>,
    environment: i32,
    account: u64,
    market: i32,
) -> Bound<'_, PyBytes> {
    PyBytes::new(
        py,
        &positions::request(positions::Header {
            environment,
            account,
            market,
            japan_type: None,
        }),
    )
}

// V1 retains the SDK's "N/A" for absent optional fields and emits null for non-finite numbers.
pub(super) fn number(row: &Bound<'_, PyDict>, key: &str, value: Option<f64>) -> PyResult<()> {
    match value {
        None => row.set_item(key, "N/A"),
        Some(v) => row.set_item(key, v.is_finite().then_some(v)),
    }
}

#[pyfunction]
pub fn opend_positions_page<'py>(
    py: Python<'py>,
    data: &[u8],
) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let reply = order_flow::decode::<positions::Page>(data)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let page = match reply {
        Ok(p) => p,
        Err(detail) => return Ok((-1, detail, None)),
    };
    let rows = PyList::empty(py);
    for p in page.positions {
        let row = PyDict::new(py);
        row.set_item(
            "code",
            format!(
                "{}.{}",
                positions::security_market(p.security_market),
                p.code
            ),
        )?;
        row.set_item("stock_name", p.name)?;
        row.set_item("position_market", accounts::market(p.market.unwrap_or(0)))?;
        number(&row, "qty", Some(p.quantity))?;
        number(&row, "can_sell_qty", Some(p.sellable))?;
        number(&row, "cost_price", p.cost)?;
        row.set_item("cost_price_valid", p.cost.is_some())?;
        number(&row, "average_cost", p.average_cost)?;
        number(&row, "diluted_cost", p.diluted_cost)?;
        number(&row, "market_val", Some(p.market_value))?;
        number(&row, "nominal_price", Some(p.price))?;
        number(&row, "pl_ratio", p.ratio.map(|v| v * 100.0))?;
        row.set_item("pl_ratio_valid", p.ratio.is_some())?;
        number(
            &row,
            "pl_ratio_avg_cost",
            p.average_ratio.map(|v| v * 100.0),
        )?;
        number(&row, "pl_val", Some(p.profit.unwrap_or_default()))?;
        row.set_item("pl_val_valid", p.profit.is_some())?;
        for (key, value) in [
            ("today_buy_qty", p.day_buy_quantity),
            ("today_buy_val", p.day_buy_value),
            ("today_pl_val", p.day_profit),
            ("today_trd_val", p.day_trade_value),
            ("today_sell_qty", p.day_sell_quantity),
            ("today_sell_val", p.day_sell_value),
        ] {
            number(&row, key, value)?;
        }
        row.set_item(
            "position_side",
            match p.side {
                Some(0) => "LONG",
                Some(1) => "SHORT",
                _ => "N/A",
            },
        )?;
        number(&row, "unrealized_pl", p.unrealized)?;
        number(&row, "realized_pl", p.realized)?;
        row.set_item("currency", positions::currency(p.currency))?;
        row.set_item("position_id", p.id.to_string())?;
        match p.combo {
            Some(id) => row.set_item("combo_id", id)?,
            None => row.set_item("combo_id", "N/A")?,
        }
        row.set_item("strategy_type", positions::strategy(p.strategy))?;
        row.set_item(
            "position_type",
            match p.kind {
                Some(1) => "COMBINED",
                Some(2) => "LEG",
                _ => "N/A",
            },
        )?;
        row.set_item(
            "acc_id",
            p.account
                .map(|id| id.to_string())
                .unwrap_or_else(|| "N/A".into()),
        )?;
        row.set_item(
            "jp_acc_type",
            accounts::japan_type(p.japan_type.unwrap_or(0)),
        )?;
        number(&row, "payout_if_win", p.payout)?;
        rows.append(row)?;
    }
    Ok((0, String::new(), Some(rows)))
}
