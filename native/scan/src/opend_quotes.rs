//! Watchlist quote projection and the fifteen-second stale-on-error snapshot cache.
use nas_market_opend::snapshot;
use pyo3::{
    exceptions::{PyException, PyRuntimeError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyBytes, PyDict, PyFloat, PyList, PyTuple},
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

/// Retain Python float conversion for SDK and third-party DataFrame scalar types.
fn frame_number(row: &Bound<'_, PyAny>, key: &str) -> PyResult<Option<f64>> {
    let py = row.py();
    let value = row.call_method1("get", (key,))?;
    match py.get_type::<PyFloat>().call1((value,)) {
        Ok(number) => {
            let number: f64 = number.extract()?;
            Ok(number.is_finite().then_some(number))
        }
        Err(error)
            if error.is_instance_of::<PyTypeError>(py)
                || error.is_instance_of::<PyValueError>(py) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

#[pyfunction]
pub fn opend_snapshot_frame<'py>(data: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyList>> {
    let py = data.py();
    let rows = PyList::empty(py);
    for record in data.call_method1("to_dict", ("records",))?.try_iter()? {
        let record = record?;
        let price = frame_number(&record, "last_price")?;
        let previous = frame_number(&record, "prev_close_price")?;
        let row = PyDict::new(py);
        row.set_item("symbol", record.get_item("code")?.str()?)?;
        let text = |key: &str| -> PyResult<String> {
            let value = record.call_method1("get", (key,))?;
            if value.is_truthy()? {
                Ok(value.str()?.to_string())
            } else {
                Ok(String::new())
            }
        };
        row.set_item("name", text("name")?)?;
        row.set_item("price", price)?;
        let change = price
            .zip(previous.filter(|v| *v > 0.))
            .map(|(last, prev)| {
                PyFloat::new(py, (last / prev - 1.) * 100.).call_method1("__round__", (2,))
            })
            .transpose()?;
        row.set_item("change_percent", change)?;
        for (key, field) in [
            ("pre_price", "pre_price"),
            ("pre_change_percent", "pre_change_rate"),
            ("after_price", "after_price"),
            ("after_change_percent", "after_change_rate"),
            ("overnight_price", "overnight_price"),
            ("overnight_change_percent", "overnight_change_rate"),
        ] {
            row.set_item(key, frame_number(&record, field)?)?;
        }
        row.set_item("update_time", text("update_time")?)?;
        rows.append(row)?;
    }
    Ok(rows)
}

#[pyfunction]
pub fn opend_snapshot_cache<'py>(
    cache: &Bound<'py, PyDict>,
    key: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    fetch: &Bound<'py, PyAny>,
    status: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, bool)> {
    cached(
        cache,
        key,
        clock,
        || fetch.call0(),
        |name, value| status.call1((name, value)).map(drop),
    )
}
type Obj<'py> = Bound<'py, PyAny>;

fn cached<'py>(
    cache: &Bound<'py, PyDict>,
    key: &Obj<'py>,
    clock: &Obj<'py>,
    fetch: impl FnOnce() -> PyResult<Obj<'py>>,
    status: impl Fn(&str, Obj<'py>) -> PyResult<()>,
) -> PyResult<(Obj<'py>, bool)> {
    let cached = cache.get_item(key)?;
    if let Some(item) = &cached {
        if clock.call0()?.extract::<f64>()? - item.get_item(0)?.extract::<f64>()? < 15. {
            return Ok((item.get_item(1)?, false));
        }
    }
    let refresh = || {
        let rows = fetch()?;
        cache.set_item(key, (clock.call0()?, &rows))?;
        status("last_activity", clock.call0()?)?;
        Ok((rows, false))
    };
    match refresh() {
        Err(e) if PyErr::is_instance_of::<PyException>(&e, cache.py()) => {
            status("last_error", e.value(cache.py()).str()?.into_any())?;
            if let Some(item) = cached {
                Ok((item.get_item(1)?, true))
            } else {
                Err(e)
            }
        }
        result => result,
    }
}

#[pyfunction]
fn unpack_snapshot<'py>(message: &Obj<'py>) -> PyResult<(i32, String, Option<Bound<'py, PyList>>)> {
    let py = message.py();
    let bytes = message.call_method0("SerializePartialToString")?;
    let symbol = py
        .import("moomoo.common.utils")?
        .getattr("merge_qot_mkt_stock_str")?;
    opend_snapshot_page(py, bytes.downcast::<PyBytes>()?.as_bytes(), &symbol)
}

pub(crate) fn snapshots<'py>(
    bridge: &Obj<'py>,
    symbols: &Obj<'py>,
    sdk: &Obj<'py>,
    module: &Obj<'py>,
) -> PyResult<(Obj<'py>, bool)> {
    let py = bridge.py();
    let mut codes: Vec<String> = symbols
        .try_iter()?
        .map(|s| s?.extract())
        .collect::<PyResult<_>>()?;
    codes.sort_unstable();
    codes.dedup();
    let key = PyTuple::new(py, &codes)?;
    let clock = module.getattr("time")?.getattr("monotonic")?;
    crate::python_db::with_manager(&bridge.getattr("lock")?, |_| {
        cached(
            bridge.getattr("snapshot_cache")?.downcast()?,
            key.as_any(),
            &clock,
            || {
                let ctx = bridge.call_method0("ensure")?;
                bridge.call_method0("rate_limit")?;
                let native = !codes.is_empty()
                    && ["_get_sync_query_processor", "get_security_firm"]
                        .iter()
                        .all(|name| ctx.get_type().getattr(*name).is_ok_and(|m| m.is_callable()));
                let stocks = PyList::new(py, &codes)?;
                let result = if native {
                    let query = ctx.call_method1(
                        "_get_sync_query_processor",
                        (
                            module.getattr("pack_snapshot")?,
                            wrap_pyfunction!(unpack_snapshot, py)?,
                        ),
                    )?;
                    let args = PyDict::new(py);
                    args.set_item("stock_list", stocks)?;
                    args.set_item("conn_id", ctx.call_method0("get_sync_conn_id")?)?;
                    args.set_item("security_firm", ctx.call_method0("get_security_firm")?)?;
                    query.call((), Some(&args))?
                } else {
                    ctx.call_method1("get_market_snapshot", (stocks,))?
                };
                if result.get_item(0)?.ne(sdk.getattr("RET_OK")?)? {
                    return Err(PyRuntimeError::new_err(
                        result.get_item(1)?.str()?.to_string(),
                    ));
                }
                if native {
                    result.get_item(2)
                } else {
                    Ok(opend_snapshot_frame(&result.get_item(1)?)?.into_any())
                }
            },
            |name, value| bridge.setattr(name, value),
        )
    })
}
