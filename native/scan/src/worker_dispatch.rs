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
        "strategy_list" | "accounts" | "preferences" => 0,
        "strategy_events" | "state" | "quote" => 1,
        "journal" | "snapshot" | "option_chain" => 2,
        "nearest_option" => 3,
        "option_size" => 6,
        _ => return Err(invalid(py)),
    };
    let args = validated(values, count)?;
    if matches!(method, "strategy_list" | "strategy_events") {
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
        "lock" => 0,
        "reconcile" | "preferences" | "strategy_save" | "strategy_test" | "strategy_start"
        | "strategy_delete" | "strategy_disarm" => 1,
        "preview" | "acknowledge_unknown" | "resume_protection" | "strategy_arm" => 2,
        "unlock" | "commit" => 3,
        _ => return Err(invalid(rpc.py())),
    };
    let args = validated(values, count)?;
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
