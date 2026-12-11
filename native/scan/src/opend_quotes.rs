//! Watchlist quote projection and the fifteen-second stale-on-error snapshot cache.
use nas_market_opend::snapshot;
use pyo3::{
    exceptions::{PyException, PyValueError},
    prelude::*,
    types::{PyBytes, PyDict, PyFloat, PyList},
};

#[pyfunction]
pub fn opend_quote_frame<'py>(
    py: Python<'py>,
    protocol: u32,
    serial: u32,
    plain: &[u8],
    transmitted: &[u8],
) -> PyResult<Bound<'py, PyBytes>> {
    let frame = nas_market_opend::quote_frame(protocol, serial, plain, transmitted)
        .ok_or_else(|| PyValueError::new_err("OpenD frame exceeds its 32-bit length field"))?;
    Ok(PyBytes::new(py, &frame))
}

#[pyfunction]
pub fn opend_snapshot_request<'py>(
    py: Python<'py>,
    symbols: Vec<String>,
    markets: std::collections::HashMap<String, i32>,
    firm: Option<i32>,
) -> (String, Option<Bound<'py, PyBytes>>) {
    match snapshot::request(symbols, &markets, firm) {
        Ok(data) => (String::new(), Some(PyBytes::new(py, &data))),
        Err(message) => (message, None),
    }
}

#[pyfunction]
pub fn opend_snapshot_page<'py>(
    py: Python<'py>,
    data: &[u8],
    symbol: &Bound<'py, PyAny>,
) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let decoded = snapshot::decode(data).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let quotes = match decoded {
        Ok(values) => values,
        Err(detail) => return Ok((-1, detail, None)),
    };
    let rows = PyList::empty(py);
    for quote in quotes {
        let row = PyDict::new(py);
        let security = quote.security.unwrap_or_default();
        row.set_item("symbol", symbol.call1((security.market, security.code))?)?;
        row.set_item("name", quote.name.as_deref().unwrap_or("N/A"))?;
        row.set_item("price", quote.last.is_finite().then_some(quote.last))?;
        let change = (quote.last.is_finite() && quote.previous.is_finite() && quote.previous > 0.)
            .then(|| {
                let percent = (quote.last / quote.previous - 1.) * 100.;
                PyFloat::new(py, percent).call_method1("__round__", (2,))
            })
            .transpose()?;
        row.set_item("change_percent", change)?;
        for (price_key, change_key, session) in [
            ("pre_price", "pre_change_percent", quote.pre),
            ("after_price", "after_change_percent", quote.after),
            (
                "overnight_price",
                "overnight_change_percent",
                quote.overnight,
            ),
        ] {
            let session = session.unwrap_or_default();
            row.set_item(price_key, session.price.filter(|v| v.is_finite()))?;
            row.set_item(change_key, session.change.filter(|v| v.is_finite()))?;
        }
        row.set_item("update_time", quote.time)?;
        rows.append(row)?;
    }
    Ok((0, String::new(), Some(rows)))
}

#[pyfunction]
pub fn opend_snapshot_cache<'py>(
    cache: &Bound<'py, PyDict>,
    key: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    fetch: &Bound<'py, PyAny>,
    status: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, bool)> {
    let cached = cache.get_item(key)?;
    if let Some(item) = &cached {
        if clock.call0()?.extract::<f64>()? - item.get_item(0)?.extract::<f64>()? < 15. {
            return Ok((item.get_item(1)?, false));
        }
    }
    let refresh = || {
        let rows = fetch.call0()?;
        cache.set_item(key, (clock.call0()?, &rows))?;
        status.call1(("last_activity", clock.call0()?))?;
        Ok((rows, false))
    };
    match refresh() {
        Err(e) if PyErr::is_instance_of::<PyException>(&e, cache.py()) => {
            status.call1(("last_error", e.value(cache.py()).str()?))?;
            if let Some(item) = cached {
                Ok((item.get_item(1)?, true))
            } else {
                Err(e)
            }
        }
        result => result,
    }
}
