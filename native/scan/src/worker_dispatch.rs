//! Private socket dispatch. Keep market reads, broker reads and mutations on
//! separate allowlists. All handlers return awaitables for the existing event loop.
use crate::settings::http_error;
use pyo3::{
    prelude::*,
    types::{PyList, PyString},
};

type Obj<'py> = Bound<'py, PyAny>;

fn invalid(py: Python<'_>) -> PyErr {
    http_error(py, 422, Some("请求字段或格式不正确"))
}

fn thread<'py>(callback: &Obj<'py>, args: &Bound<'py, PyList>) -> PyResult<Obj<'py>> {
    let call = args.get_slice(0, args.len());
    call.insert(0, callback)?;
    args.py()
        .import("asyncio")?
        .call_method1("to_thread", call.to_tuple())
}

#[pyfunction]
pub fn market_dispatch<'py>(
    host: &Obj<'py>,
    method: &str,
    args: &Bound<'py, PyList>,
) -> PyResult<Obj<'py>> {
    let py = host.py();
    match method {
        "status"
        | "retry_quote"
        | "depth"
        | "order_flow"
        | "capital_flow"
        | "classified_vwap"
        | "option_volume_profile"
        | "search_symbols"
        | "chip_summary" => thread(&host.getattr(method)?, args),
        "symbol_names" if args.len() == 2 => {
            let request = crate::quote_status::names_request(
                host.clone(),
                &args.get_item(0)?,
                args.get_item(1)?.extract()?,
            )?;
            host.call_method1("drive", (request,))
        }
        "quotes" | "bars_response" | "bars_window" | "older_bars" | "indicators"
        | "opening_range" | "import_watchlists" => host.call_method1(method, args.to_tuple()),
        "strategy_evaluate" | "python_indicator" | "validate_python_indicator" => {
            let model = if method == "strategy_evaluate" {
                "StrategyEvaluation"
            } else {
                "PythonIndicatorRequest"
            };
            let request = host
                .getattr(model)?
                .call_method1("model_validate", (args.get_item(0)?,))?;
            if method == "validate_python_indicator" {
                py.import("asyncio")?
                    .call_method1("to_thread", (host.getattr(method)?, request))
            } else {
                host.call_method1(method, (request,))
            }
        }
        "chan" if args.len() == 6 => thread(&host.getattr("app")?.getattr("state")?.getattr("chan_read")?, args),
        "chan" => Err(invalid(py)),
        "archive_wake" if args.is_empty() => host
            .getattr("app")?
            .getattr("state")?
            .call_method0("archive_wake"),
        "time_grid" => {
            if args.len() != 5 {
                return Err(invalid(py));
            }
            let day = py
                .import("datetime")?
                .getattr("date")?
                .call_method1("fromisoformat", (args.get_item(3)?,))?;
            host.getattr("app")?.getattr("state")?.call_method1(
                "time_grid",
                (
                    args.get_item(0)?,
                    args.get_item(1)?,
                    args.get_item(2)?,
                    day,
                    args.get_item(4)?,
                ),
            )
        }
        _ => host
            .getattr("app")?
            .getattr("state")?
            .call_method1("scanner_dispatch", (method, args)),
    }
}

fn validated<'py>(value: &Obj<'py>, count: usize) -> PyResult<Bound<'py, PyList>> {
    let args = value
        .downcast::<PyList>()
        .map_err(|_| invalid(value.py()))?;
    if args.len() != count {
        return Err(invalid(value.py()));
    }
    Ok(args.get_slice(0, count))
}
fn rpc_call<'py>(rpc: &Obj<'py>, method: &str, args: &Bound<'py, PyList>) -> PyResult<Obj<'py>> {
    args.insert(0, method)?;
    rpc.call1(args.to_tuple())
}

#[pyfunction]
pub fn broker_read_dispatch<'py>(
    rpc: &Obj<'py>,
    reads: &Obj<'py>,
    price_type: &Obj<'py>,
    method: &str,
    values: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = rpc.py();
    let count = match method {
        "opend_status" | "opend_captcha" if reads.contains(method)? => 0,
        "strategy_list" | "accounts" | "preferences" => 0,
        "strategy_events" | "state" | "quote" => 1,
        "journal" | "snapshot" | "option_chain" => 2,
        "nearest_option" => 3,
        "option_size" => 6,
        _ => return Err(invalid(py)),
    };
    let args = validated(values, count)?;
    if matches!(
        method,
        "strategy_list" | "strategy_events" | "opend_status" | "opend_captcha"
    ) {
        return reads.get_item(method)?.call1(args.to_tuple());
    }
    if matches!(method, "option_chain" | "nearest_option" | "option_size") {
        let i = if method == "option_size" { 2 } else { 0 };
        let code = args.get_item(i)?;
        if !code.is_instance_of::<PyString>() {
            return Err(invalid(py));
        }
        // The outer listener already uppercases ASCII codes.
        if !code.call_method0("isascii")?.is_truthy()? {
            args.set_item(i, code.call_method0("upper")?)?;
        }
    }
    if method == "option_size" {
        let price = args.get_item(5)?;
        if price.is_instance_of::<PyString>() {
            let price = price_type
                .call_method1("validate_python", (price,))
                .map_err(|_| invalid(py))?;
            args.set_item(5, price)?;
        }
    }
    rpc_call(rpc, method, &args)
}

#[pyfunction]
pub fn broker_write_dispatch<'py>(
    rpc: &Obj<'py>,
    strategies: &Obj<'py>,
    writes: &Obj<'py>,
    method: &str,
    values: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let count = match method {
        "opend_input" if writes.contains(method)? => 1,
        "lock" => 0,
        "reconcile" | "preferences" | "strategy_save" | "strategy_test" | "strategy_start"
        | "strategy_delete" | "strategy_disarm" => 1,
        "preview" | "acknowledge_unknown" | "resume_protection" | "strategy_arm" => 2,
        "unlock" | "commit" => 3,
        _ => return Err(invalid(rpc.py())),
    };
    let args = validated(values, count)?;
    if method == "opend_input" {
        use nas_market_trading::login_input;
        let py = rpc.py();
        let raw = args.get_item(0)?;
        let raw = raw
            .downcast::<PyString>()
            .map_err(|_| invalid(py))?
            .to_cow()?;
        if raw.len() > login_input::MAX_BYTES {
            return Err(http_error(py, 413, Some(login_input::TOO_LARGE)));
        }
        let input = login_input::parse(raw.as_bytes())
            .ok_or_else(|| http_error(py, 422, Some(login_input::INVALID)))?;
        return writes
            .get_item(method)?
            .call1((input.action, input.revision, input.value));
    }
    if method.starts_with("strategy_") {
        return writes.get_item(method)?.call1(args.to_tuple());
    }
    if method == "lock" {
        strategies.call_method0("disarm_all")?;
    }
    if matches!(
        method,
        "reconcile" | "acknowledge_unknown" | "resume_protection"
    ) {
        for i in 0..count {
            let value = args.get_item(i)?;
            if !value.is_instance_of::<PyString>() {
                args.set_item(i, value.str()?)?;
            }
        }
    }
    rpc_call(rpc, method, &args)
}

// Use the installed request model so that both transports enforce the same
// indicator, timeframe and watch-instruction constraints.
#[pyfunction]
pub fn analysis_dispatch<'py>(
    handlers: &Obj<'py>,
    method: &str,
    values: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = handlers.py();
    let count = match method {
        "submit" => 2,
        "poll" => 1,
        "sync" if handlers.contains("sync")? => 1,
        "fibonacci" if handlers.contains("fibonacci")? => 3,
        "structure" if handlers.contains("structure")? => 8,
        _ => return Err(invalid(py)),
    };
    let args = validated(values, count)?;
    if matches!(method, "submit" | "sync") {
        let model = py
            .import("app.market_analysis")?
            .getattr("AnalysisRequest")?;
        match model.call_method1("model_validate", (args.get_item(0)?,)) {
            Ok(body) => args.set_item(0, body)?,
            Err(err) => {
                if !err.is_instance(py, &py.import("pydantic")?.getattr("ValidationError")?) {
                    return Err(err);
                }
                // The TLS service never reflects invalid input. Chart clients
                // expect FastAPI's field locations, including the body prefix.
                if handlers.contains("sync")? {
                    return Err(invalid(py));
                }
                let options = pyo3::types::PyDict::new(py);
                options.set_item("include_url", false)?;
                let errors = err.value(py).call_method("errors", (), Some(&options))?;
                let detail = py
                    .import("fastapi.encoders")?
                    .call_method1("jsonable_encoder", (errors,))?;
                for entry in detail.try_iter()? {
                    entry?
                        .get_item("loc")?
                        .call_method1("insert", (0, "body"))?;
                }
                return Err(PyErr::from_value(
                    py.import("fastapi")?
                        .call_method1("HTTPException", (422, detail))?,
                ));
            }
        }
    }
    thread(&handlers.get_item(method)?, &args)
}
