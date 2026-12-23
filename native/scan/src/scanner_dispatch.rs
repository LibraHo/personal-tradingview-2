//! Both the private listener and the schema-compatible HTTP handlers use this
//! queue. Run mutations in the scheduler's task and offload blocking snapshots.
use crate::{monitor_views::scan_cached_days, scan_io::ScanRequest, settings::http_error};
use pyo3::{
    exceptions::{PyImportError, PyKeyError, PyOSError, PyRuntimeError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyInt, PyList, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;

enum Step<T> {
    Ready(T),
    Wait(T),
    Reload(T),
}

fn start<'py>(
    service: &Obj<'py>,
    state: &Obj<'py>,
    analytics: &Obj<'py>,
    rows: &Obj<'py>,
    method: &str,
    args: &Bound<'py, PyTuple>,
) -> PyResult<Step<Obj<'py>>> {
    use Step::*;
    let py = service.py();
    let missing = || http_error(py, 404, Some("记录不存在"));
    let valid = match method {
        "health" => args.is_empty(),
        "monitors" => args.len() <= 1,
        "stock" | "create" | "delete" | "limit_board" => args.len() == 1,
        "edit" | "enabled" | "retry" | "control" | "analytics" | "monitor_calendar" | "inbox" => {
            args.len() == 2
        }
        "bars" => args.len() == 3,
        "run" => args.len() == 5,
        "radar" | "sector" if args.is_empty() => false,
        "radar" | "sector" => match args.get_item(0)?.extract::<String>()?.as_str() {
            "catalog" | "emotion" => args.len() == 3,
            "heatmap" => args.len() == 4,
            "members" => args.len() == 2,
            _ => return Err(missing()),
        },
        _ => return Err(missing()),
    };
    if !valid {
        return Err(http_error(py, 422, Some("请求字段或格式不正确")));
    }
    let thread = || py.import("asyncio")?.getattr("to_thread");
    let first = || args.get_item(0);
    Ok(match method {
        "inbox" => {
            let invalid = || http_error(py, 422, Some("请求字段或格式不正确"));
            let cursor = |i| {
                let v = args.get_item(i)?;
                if !v.is_exact_instance_of::<PyInt>() {
                    return Err(invalid());
                }
                v.extract::<i64>().map_err(|_| invalid())
            };
            let (read, clear) = (cursor(0)?, cursor(1)?);
            if !nas_market_storage::jobs::valid_inbox_request(read, clear) {
                return Err(invalid());
            }
            // Reuse the exact ASGI handler's Rust SQLite state machine and
            // connection factory; never block the scheduler with a DB wait.
            let callback = py.import("nasmarket_scan_native")?.getattr("scan_inbox")?;
            Wait(thread()?.call1((callback, service.getattr("db")?, read, clear))?)
        }
        "health" => Wait(thread()?.call1((service.getattr("main")?.getattr("status")?,))?),
        "bars" => Wait(service.call_method1("load", (first()?, args.get_item(1)?))?),
        "analytics" => Ready(analytics.call_method1("get", args)?),
        "limit_board" => Wait(thread()?.call1((analytics.getattr("limit_board")?, first()?))?),
        "sector" | "radar" => {
            let feature = first()?.extract::<String>()?;
            let call = PyList::empty(py);
            call.append(service.getattr("radar")?.getattr(feature.as_str())?)?;
            for arg in args.iter().skip(1) {
                call.append(arg)?;
            }
            let query = if method == "sector" {
                thread()?
            } else {
                state.getattr("radar_query")?
            };
            Wait(query.call1(call.to_tuple())?)
        }
        "run" => {
            let plan = service.call_method1("get", ("plans", first()?))?;
            Wait(service.call_method1(
                "submit",
                (
                    plan,
                    py.None(),
                    args.get_item(1)?,
                    args.get_item(2)?,
                    args.get_item(3)?,
                    args.get_item(4)?,
                ),
            )?)
        }
        "retry" | "control" => Wait(service.call_method1(method, args)?),
        "delete" => Wait(service.call_method1("delete_monitor", args)?),
        "monitor_calendar" => Ready(
            scan_cached_days(service, first()?.extract()?, args.get_item(1)?.extract()?)?
                .into_any(),
        ),
        "monitors" => Wait(if args.is_empty() {
            thread()?.call1((rows,))?
        } else {
            thread()?.call1((rows, first()?))?
        }),
        "stock" => Wait(thread()?.call1((service.getattr("create_stock_watch")?, first()?))?),
        "create" => Wait(service.call_method1("create_monitor", args)?),
        "edit" => {
            let id = first()?;
            let updates = args.get_item(1)?;
            let changed = py.import("builtins")?.call_method1("set", (&updates,))?;
            service.call_method1("update_monitor", (&id, updates, changed))?;
            Reload(id)
        }
        "enabled" => {
            let id = first()?;
            let enabled = args.get_item(1)?;
            let flags = PyDict::new(py);
            flags.set_item("enabled", &enabled)?;
            flags.set_item("next_run", 0)?;
            flags.set_item("force_run", enabled)?;
            if service
                .call_method("set_monitor_flags", (&id,), Some(&flags))?
                .is_truthy()?
            {
                Reload(id)
            } else {
                Ready(PyList::empty(py).into_any())
            }
        }
        _ => return Err(missing()),
    })
}

fn translate(py: Python<'_>, method: &str, conflict: &Obj<'_>, err: PyErr) -> PyErr {
    let code = match method {
        "radar" | "health" | "monitors" | "monitor_calendar" => return err,
        "sector" if err.is_instance_of::<PyValueError>(py) => 422,
        "sector"
            if err.is_instance_of::<PyOSError>(py)
                || err.is_instance_of::<PyRuntimeError>(py)
                || err.is_instance_of::<PyImportError>(py) =>
        {
            503
        }
        "sector" => return err,
        "limit_board"
            if err.is_instance_of::<PyValueError>(py)
                || err.is_instance_of::<PyOSError>(py)
                || err.is_instance_of::<PyKeyError>(py)
                || err.is_instance_of::<PyTypeError>(py) =>
        {
            if err.value(py).to_string() == "请选择最近五个交易日" {
                422
            } else {
                503
            }
        }
        "limit_board" => return err,
        _ if err.is_instance(py, conflict) => 409,
        _ if err.is_instance_of::<PyKeyError>(py) => {
            return http_error(py, 404, Some("记录不存在"))
        }
        _ if err.is_instance_of::<PyValueError>(py) => 422,
        _ => return err,
    };
    let mapped = http_error(py, code, Some(&err.value(py).to_string()));
    mapped.set_cause(py, Some(err));
    mapped
}

#[pyfunction]
pub fn scanner_dispatch(
    service: Py<PyAny>,
    state: Py<PyAny>,
    analytics: Py<PyAny>,
    rows: Py<PyAny>,
    board: Py<PyAny>,
    conflict: Py<PyAny>,
    method: String,
    args: Py<PyTuple>,
) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let map = |e| Python::with_gil(|py| translate(py, &method, conflict.bind(py), e));
        let reload = |id: Py<PyAny>| {
            Python::with_gil(|py| {
                py.import("asyncio")?
                    .call_method1("to_thread", (&rows, id))
                    .map(Bound::unbind)
            })
        };
        let step = Python::with_gil(|py| {
            start(
                service.bind(py),
                state.bind(py),
                analytics.bind(py),
                rows.bind(py),
                &method,
                args.bind(py),
            )
            .map(|step| match step {
                Step::Ready(v) => Step::Ready(v.unbind()),
                Step::Wait(v) => Step::Wait(v.unbind()),
                Step::Reload(v) => Step::Reload(v.unbind()),
            })
        })
        .map_err(map)?;
        let result = match step {
            Step::Ready(value) => return Ok(value),
            Step::Reload(id) => return io.wait(reload(id)?).await,
            Step::Wait(work) => io.wait(work).await.map_err(map)?,
        };
        match method.as_str() {
            "stock" | "create" => {
                let id = Python::with_gil(|py| result.bind(py).get_item("id").map(Bound::unbind))?;
                io.wait(reload(id)?).await
            }
            "health" => Python::with_gil(|py| {
                let worker = service.getattr(py, "worker")?;
                let running =
                    !worker.is_none(py) && !worker.bind(py).call_method0("done")?.is_truthy()?;
                Ok((result, running).into_pyobject(py)?.into_any().unbind())
            }),
            "bars" => Python::with_gil(|py| {
                let market = args.bind(py).get_item(2)?;
                let sources = service
                    .bind(py)
                    .call_method1("market_sources", (&market,))?;
                let route = sources.call_method1("get", (market, PyDict::new(py)))?;
                Ok((result, route).into_pyobject(py)?.into_any().unbind())
            }),
            "limit_board" => Python::with_gil(|py| {
                let options = PyDict::new(py);
                options.set_item("exclude_unset", true)?;
                board
                    .bind(py)
                    .call_method1("model_validate", (result,))?
                    .call_method("model_dump", (), Some(&options))
                    .map(Bound::unbind)
            }),
            _ => Ok(result),
        }
    })
}
