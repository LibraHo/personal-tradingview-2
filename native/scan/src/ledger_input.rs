//! Validation and request fingerprints for the legacy typed ledger inputs.
use nas_market_storage::ledger_instrument;
use pyo3::{
    exceptions::PyKeyError,
    prelude::*,
    types::{PyDict, PyInt, PyList, PySet},
};

type Obj<'py> = Bound<'py, PyAny>;
fn fail<T>(py: Python<'_>, message: &str) -> PyResult<T> {
    Err(PyErr::from_value(
        py.import("fastapi")?
            .call_method1("HTTPException", (422, message))?,
    ))
}

#[pyfunction]
pub fn ledger_validate_symbol(py: Python<'_>, symbol: &str, market: &str) -> PyResult<()> {
    if !matches!(market, "CN" | "US") {
        return Err(PyKeyError::new_err(market.to_owned()));
    }
    if !ledger_instrument::symbol(symbol, market) {
        return fail(py, "请填写当前市场的标的代码");
    }
    Ok(())
}

#[pyfunction]
pub fn ledger_check_instrument(row: &Obj<'_>, market: &str) -> PyResult<()> {
    let py = row.py();
    let symbol: String = row.getattr("symbol")?.extract()?;
    ledger_validate_symbol(py, &symbol, market)?;
    let mut code: String = row.getattr("code")?.extract()?;
    if market == "US" && !code.is_ascii() {
        // V1 accepts Unicode decimal digits in the strike suffix, with a ten-character limit.
        if let Some((prefix, digits)) = code.rsplit_once(['C', 'P']) {
            let text = pyo3::types::PyString::new(py, digits);
            if (1..=10).contains(&digits.chars().count())
                && text.call_method0("isdecimal")?.is_truthy()?
            {
                code = format!(
                    "{}{}",
                    &code[..prefix.len() + 1],
                    py.get_type::<PyInt>().call1((text,))?.str()?
                );
            }
        }
    }
    let expiry = row.getattr("expiry")?;
    let expiry = if expiry.is_none() {
        None
    } else {
        Some(
            expiry
                .call_method1("strftime", ("%y%m%d",))?
                .extract::<String>()?,
        )
    };
    let right: Option<String> = row.getattr("right")?.extract()?;
    let error = ledger_instrument::instrument_error(
        market,
        &symbol,
        &code,
        row.getattr("kind")?.eq("stock")?,
        expiry.as_deref(),
        row.getattr("strike")?.extract()?,
        right.as_deref(),
    );
    if let Some(message) = error {
        return fail(py, message);
    }
    Ok(())
}

#[pyfunction]
pub fn ledger_trade_fields<'py>(raw: &Obj<'py>, module: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let fields = PyDict::new(raw.py());
    for key in module
        .getattr("Trade")?
        .getattr("model_fields")?
        .try_iter()?
    {
        let key = key?.downcast_into::<pyo3::types::PyString>()?;
        fields.set_item(&key, raw.getattr(&key)?)?;
    }
    let expiry = raw.getattr("expiry")?;
    if !expiry.is_none() {
        fields.set_item("expiry", expiry.call_method0("isoformat")?)?;
    }
    fields.set_item("at", module.call_method1("stamp", (raw.getattr("at")?,))?)?;
    Ok(fields)
}

#[pyfunction]
pub fn ledger_manual_fields<'py>(
    market: &str,
    body: &Obj<'py>,
    module: &Obj<'py>,
) -> PyResult<(Bound<'py, PyDict>, Bound<'py, PyDict>)> {
    let py = body.py();
    body.call_method1("check", (market,))?;
    if market == "US" && !body.getattr("manual_confirm")?.is_truthy()? {
        return fail(py, "美股成交由券商同步，明确补录时请传 manual_confirm=true");
    }
    let fields = ledger_trade_fields(body, module)?;
    let payload = fields.copy()?;
    for key in ["account", "broker_id", "plan_id", "source"] {
        payload.set_item(key, body.getattr(key)?)?;
    }
    Ok((fields, payload))
}

// Keep the V1 JSON encoder for sorted Unicode keys, float spelling and
// arbitrary-size integers. Historic receipts are keyed by these exact bytes.
#[pyfunction]
pub fn ledger_digest(value: &Obj<'_>, module: &Obj<'_>) -> PyResult<String> {
    let raw = module.call_method1("dump", (value,))?;
    Ok(nas_market_trading::sha256_hex(
        raw.call_method0("encode")?.extract()?,
    ))
}

#[pyfunction]
pub fn ledger_snapshot_fingerprint<'py>(
    as_of: &Obj<'py>,
    complete: &Obj<'py>,
    source: &Obj<'py>,
    rows: &Obj<'py>,
    module: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = as_of.py();
    // Broker corrections may have the same snapshot time and position rows.
    // They must still pass through the execution import on every sync.
    if nas_market_storage::ledger::broker_source(&source.extract::<String>()?) {
        return Ok(py.None().into_bound(py));
    }
    let values = PyList::new(py, [as_of, complete, source, rows])?;
    Ok(ledger_digest(&values, module)?
        .into_pyobject(py)?
        .into_any())
}

#[pyfunction]
pub fn ledger_reconcile_fields<'py>(value: &Obj<'py>) -> PyResult<Obj<'py>> {
    if let Ok(fields) = value.downcast::<PyDict>() {
        // Match the native review form: both names together remain an extra
        // field error, and Pydantic still validates the original scalar.
        if !fields.contains("broker_fill_id")? {
            if let Some(old) = fields.get_item("opend_id")? {
                let normalized = fields.copy()?;
                normalized.del_item("opend_id")?;
                normalized.set_item("broker_fill_id", old)?;
                return Ok(normalized.into_any());
            }
        }
    }
    Ok(value.clone())
}

#[pyfunction]
pub fn ledger_snapshot_rows<'py>(
    market: &str,
    body: &Obj<'py>,
    source: &Obj<'py>,
    module: &Obj<'py>,
) -> PyResult<(Obj<'py>, Obj<'py>, Bound<'py, PyDict>)> {
    let py = body.py();
    let as_of = module.call_method1("stamp", (body.getattr("as_of")?,))?;
    let account = body.getattr("account")?;
    let rows = PyDict::new(py);
    let kwargs = PyDict::new(py);
    kwargs.set_item("mode", "json")?;
    for item in body.getattr("rows")?.try_iter()? {
        let item = item?;
        item.call_method1("check", (market,))?;
        let code = item.getattr("code")?;
        if rows.contains(&code)? {
            return fail(py, "同一份持仓截图中合约代码重复");
        }
        let value = item.call_method("model_dump", (), Some(&kwargs))?;
        value.set_item("account", &account)?;
        value.set_item("as_of", &as_of)?;
        value.set_item("source", source)?;
        rows.set_item(code, value)?;
    }
    Ok((as_of, account, rows))
}

#[pyfunction]
pub fn ledger_plan_fields<'py>(market: &str, body: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = body.py();
    ledger_validate_symbol(py, &body.getattr("symbol")?.extract::<String>()?, market)?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("exclude", PySet::new(py, ["request_id", "revision"])?)?;
    let fields = body.call_method("model_dump", (), Some(&kwargs))?;
    if fields.contains("reflection")? && fields.get_item("reflection")?.is_none() {
        fields.del_item("reflection")?;
    }
    if !body.getattr("model_fields_set")?.contains("details")? {
        fields.del_item("details")?;
    }
    let details = body.getattr("details")?;
    if details.is_truthy()? {
        if market != "CN" && details.getattr("strategy")?.eq("limit_up")? {
            return fail(py, "打板计划仅适用于 A 股");
        }
        let values = fields.get_item("details")?;
        let explicit = details.getattr("model_fields_set")?;
        for name in ["strategy", "structure_mode", "tracking_period"] {
            if !explicit.contains(name)? {
                values.del_item(name)?;
            }
        }
        if !details
            .getattr("risk")?
            .getattr("model_fields_set")?
            .contains("defense_reference")?
        {
            values.get_item("risk")?.del_item("defense_reference")?;
        }
    }
    Ok(fields)
}
