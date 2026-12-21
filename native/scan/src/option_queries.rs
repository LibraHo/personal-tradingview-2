//! The market panel and broker share a quote channel but expose different
//! columns, expiration filters and errors. Keep the SDK boundary lazy.
use crate::market_flow::{project_volumes, ticker_rows};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PySet, PyString},
};

type Obj<'py> = Bound<'py, PyAny>;

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(broker_option_metadata, module)?)?;
    module.add_function(wrap_pyfunction!(market_quote_result, module)?)?;
    module.add_function(wrap_pyfunction!(market_option_profile, module)?)?;
    module.add_function(wrap_pyfunction!(market_tickers, module)?)?;
    Ok(())
}

fn supported(ctx: &Obj<'_>, symbol: &Obj<'_>, method: &str) -> PyResult<bool> {
    ctx.py()
        .import("app.opend_order_flow")?
        .call_method1("supported", (ctx, symbol, method))?
        .is_truthy()
}

fn quote_error(message: &Obj<'_>, profile: bool) -> PyResult<PyErr> {
    let limit = if profile { 220 } else { 600 };
    let detail = message
        .str()?
        .to_string()
        .chars()
        .take(limit)
        .collect::<String>();
    if profile {
        return Ok(PyValueError::new_err(detail));
    }
    Ok(PyErr::from_value(
        message
            .py()
            .import("app.broker_provider")?
            .call_method1("BrokerRejected", (detail,))?,
    ))
}

fn decoded(reply: Obj<'_>, profile: bool) -> PyResult<Obj<'_>> {
    let (status, message, rows): (Obj, Obj, Obj) = reply.extract()?;
    if status.is_truthy()? {
        return Err(quote_error(&message, profile)?);
    }
    Ok(rows)
}

#[pyfunction]
fn market_quote_result<'py>(result: &Obj<'py>) -> PyResult<Obj<'py>> {
    let (status, frame): (Obj, Obj) = result.extract()?;
    if status.ne(0)? {
        return Err(quote_error(&frame, true)?);
    }
    frame.call_method1("to_dict", ("records",))
}

/// A date query and an empty option chain are distinct. Explicitly select
/// the operation so an empty expiry passed to the profile keeps SDK semantics.
enum Query<'py> {
    Expirations,
    Contracts(Obj<'py>),
}

fn metadata<'py>(
    ctx: &Obj<'py>,
    symbol: &Obj<'py>,
    request: Query<'py>,
    broker: Option<&Obj<'py>>,
) -> PyResult<Obj<'py>> {
    let py = ctx.py();
    let profile = broker.is_none();
    let (method, expiry, can_decode) = match &request {
        Query::Expirations => ("get_option_expiration_date", py.None().into_bound(py), true),
        Query::Contracts(date) => (
            "get_option_chain",
            date.clone(),
            !profile || (date.is_truthy()? && date.is_exact_instance_of::<PyString>()),
        ),
    };
    if can_decode && supported(ctx, symbol, method)? {
        let opts = PyDict::new(py);
        opts.set_item("profile", profile)?;
        let reply = py.import("app.opend_options")?.call_method(
            "_read_metadata",
            (ctx, symbol, expiry),
            Some(&opts),
        )?;
        return decoded(reply, profile);
    }
    let result = match &request {
        Query::Contracts(date) => {
            let opts = PyDict::new(py);
            opts.set_item("start", date)?;
            opts.set_item("end", date)?;
            ctx.call_method(method, (symbol,), Some(&opts))?
        }
        Query::Expirations => ctx.call_method1(method, (symbol,))?,
    };
    let rows = match broker {
        Some(broker) => broker.call_method1("unpack", (result,))?,
        None => market_quote_result(&result)?,
    };
    if matches!(request, Query::Contracts(_)) {
        return Ok(rows);
    }
    let dates = PyList::empty(py);
    for row in rows.try_iter()? {
        dates.append(row?.get_item("strike_time")?)?;
    }
    if profile {
        Ok(dates.into_any())
    } else {
        unique_dates(&dates.into_any(), None)
    }
}

fn unique_dates<'py>(dates: &Obj<'py>, today: Option<Obj<'py>>) -> PyResult<Obj<'py>> {
    let py = dates.py();
    let unique = PySet::empty(py)?;
    for date in dates.try_iter()? {
        let date = date?;
        if let Some(today) = &today {
            if !date.ge(today)? {
                continue;
            }
        }
        unique.add(date)?;
    }
    py.import("builtins")?.call_method1("sorted", (unique,))
}

#[pyfunction]
fn broker_option_metadata<'py>(
    broker: &Obj<'py>,
    ctx: &Obj<'py>,
    symbol: &Obj<'py>,
    expiry: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let request = if expiry.is_truthy()? {
        Query::Contracts(expiry.clone())
    } else {
        Query::Expirations
    };
    metadata(ctx, symbol, request, Some(broker))
}

#[pyfunction]
fn market_option_profile<'py>(
    ctx: &Obj<'py>,
    symbol: &Obj<'py>,
    expiry: &Obj<'py>,
    rate_limit: &Obj<'py>,
) -> PyResult<Bound<'py, PyList>> {
    let py = ctx.py();
    rate_limit.call0()?;
    let chain = metadata(ctx, symbol, Query::Contracts(expiry.clone()), None)?;
    project_volumes(py, &chain, |codes| {
        rate_limit.call0()?;
        if supported(ctx, &codes.get_item(0)?, "get_market_snapshot")? {
            decoded(
                py.import("app.opend_options")?
                    .call_method1("_read_volumes", (ctx, codes))?,
                true,
            )
        } else {
            market_quote_result(&ctx.call_method1("get_market_snapshot", (codes,))?)
        }
    })
}

pub(crate) fn panel<'py>(
    ctx: &Obj<'py>,
    symbol: &Obj<'py>,
    expiry: &Obj<'py>,
    rate_limit: &Obj<'py>,
    module: &Obj<'py>,
    chain: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(ctx.py());
    if chain && expiry.is_truthy()? {
        // Keep exact vendor codes. Adjusted contracts may share a strike and side.
        rate_limit.call0()?;
        let rows = metadata(ctx, symbol, Query::Contracts(expiry.clone()), None)?;
        let contracts = PyList::empty(ctx.py());
        for row in rows.try_iter()? {
            let row = row?;
            let strike = crate::market_data::number(&row.get_item("strike_price")?)?;
            let side = row
                .get_item("option_type")?
                .str()?
                .to_string()
                .to_ascii_uppercase();
            if !strike.is_finite() || strike <= 0. || !matches!(side.as_str(), "CALL" | "PUT") {
                continue;
            }
            let item = PyDict::new(ctx.py());
            item.set_item("code", row.get_item("code")?)?;
            item.set_item("strike", strike)?;
            item.set_item("side", side)?;
            contracts.append(item)?;
        }
        result.set_item("contracts", contracts)?;
    } else if expiry.is_truthy()? {
        result.set_item(
            "rows",
            market_option_profile(ctx, symbol, expiry, rate_limit)?,
        )?;
    } else {
        rate_limit.call0()?;
        let dates = metadata(ctx, symbol, Query::Expirations, None)?;
        let zone = if chain && !symbol.extract::<String>()?.starts_with("US.") {
            "CN_TZ"
        } else {
            "ET"
        };
        let today = module
            .getattr("datetime")?
            .call_method1("now", (module.getattr(zone)?,))?
            .call_method0("date")?
            .call_method0("isoformat")?;
        result.set_item("expirations", unique_dates(&dates, Some(today))?)?;
    }
    Ok(result)
}

#[pyfunction]
fn market_tickers<'py>(ctx: &Obj<'py>, symbol: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = ctx.py();
    if supported(ctx, symbol, "get_rt_ticker")? {
        return py
            .import("app.opend_order_flow")?
            .call_method1("ticks", (ctx, symbol));
    }
    let opts = PyDict::new(py);
    opts.set_item("num", 1000)?;
    let rows = market_quote_result(&ctx.call_method("get_rt_ticker", (symbol,), Some(&opts))?)?;
    Ok(ticker_rows(py, &rows)?.into_any())
}
