use nas_market_opend::{options, order_flow, snapshot::Security};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};
#[pyfunction]
#[pyo3(signature=(market,code,expiry,firm))]
pub fn opend_options_request<'py>(
    py: Python<'py>,
    market: i32,
    code: String,
    expiry: Option<String>,
    firm: Option<i32>,
) -> Bound<'py, PyBytes> {
    PyBytes::new(
        py,
        &options::request(Security { market, code }, expiry, firm),
    )
}
#[pyfunction]
pub fn opend_expirations(raw: &[u8]) -> PyResult<(i32, String, Option<Vec<String>>)> {
    Ok(
        match order_flow::decode::<options::Dates>(raw)
            .map_err(|e| PyValueError::new_err(e.to_string()))?
        {
            Ok(page) => (0, String::new(), Some(page.sorted())),
            Err(msg) => (-1, msg, None),
        },
    )
}
#[pyfunction]
#[pyo3(signature=(raw, labels, profile=false))]
pub fn opend_contracts<'py>(
    py: Python<'py>,
    raw: &[u8],
    labels: &Bound<'py, PyDict>,
    profile: bool,
) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let page = match order_flow::decode::<options::Chain>(raw)
        .map_err(|e| PyValueError::new_err(e.to_string()))?
    {
        Ok(p) => p,
        Err(msg) => return Ok((-1, msg, None)),
    };
    let name = |key: &str, id: Option<i32>| {
        let dict = labels.as_any().get_item(key)?.downcast_into::<PyDict>()?;
        super::opend_order_flow::label(py, &dict, id)
    };
    let code = |security: &Security| -> PyResult<String> {
        Ok(format!(
            "{}.{}",
            name("market", Some(security.market))?,
            security.code
        ))
    };
    let rows = PyList::empty(py);
    for contract in page.sorted() {
        let info = contract.basic;
        let terms = contract.terms.as_ref();
        let row = PyDict::new(py);
        row.set_item("code", code(&info.security)?)?;
        if profile {
            row.set_item("option_type", name("side", terms.map(|v| v.side))?)?;
            if let Some(terms) = terms {
                row.set_item("strike_price", terms.strike)?;
            } else {
                row.set_item("strike_price", "N/A")?;
            }
            rows.append(row)?;
            continue;
        }
        row.set_item("name", info.name)?;
        row.set_item("lot_size", info.lot)?;
        row.set_item("stock_type", name("stock", info.kind)?)?;
        row.set_item("option_type", name("side", terms.map(|v| v.side))?)?;
        row.set_item(
            "stock_owner",
            terms
                .map(|v| code(&v.owner))
                .transpose()?
                .unwrap_or_default(),
        )?;
        row.set_item("strike_time", terms.map_or("", |v| &v.day))?;
        if let Some(v) = terms {
            row.set_item("strike_price", v.strike.is_finite().then_some(v.strike))?;
            row.set_item("suspension", v.suspended)?;
        } else {
            row.set_item("strike_price", "N/A")?;
            row.set_item("suspension", "N/A")?;
        }
        row.set_item("stock_id", info.id)?;
        row.set_item(
            "index_option_type",
            name("index", terms.map(|v| v.index_kind))?,
        )?;
        row.set_item(
            "expiration_cycle",
            name("cycle", terms.and_then(|v| v.cycle))?,
        )?;
        row.set_item(
            "option_standard_type",
            name("standard", terms.and_then(|v| v.standard))?,
        )?;
        row.set_item(
            "option_settlement_mode",
            name("settlement", terms.and_then(|v| v.settlement))?,
        )?;
        rows.append(row)?;
    }
    Ok((0, String::new(), Some(rows)))
}

/// Pandas infers one volume dtype per snapshot batch. Mixed batches convert all
/// integer volumes to float before V1 truncates them, including integers above 2^53.
#[pyfunction]
pub fn opend_option_snapshot_volumes<'py>(
    py: Python<'py>,
    raw: &[u8],
    symbol: &Bound<'py, PyAny>,
) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let quotes = match nas_market_opend::snapshot::decode(raw)
        .map_err(|e| PyValueError::new_err(e.to_string()))?
    {
        Ok(page) => page,
        Err(msg) => return Ok((-1, msg, None)),
    };
    let floating = quotes.iter().any(|quote| quote.hp_volume.is_some());
    let rows = PyList::empty(py);
    for quote in quotes {
        let row = PyDict::new(py);
        let security = quote.security.unwrap_or_default();
        row.set_item("code", symbol.call1((security.market, security.code))?)?;
        if floating {
            row.set_item("volume", quote.hp_volume.unwrap_or(quote.volume as f64))?;
        } else {
            row.set_item("volume", quote.volume)?;
        }
        rows.append(row)?;
    }
    Ok((0, String::new(), Some(rows)))
}
