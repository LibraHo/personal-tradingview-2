//! Chart indicator requests, validation and conversion of the chart's bars for user formulas.
use crate::settings::http_error;
use pyo3::{
    exceptions::{PySyntaxError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyList},
};

type Obj<'py> = Bound<'py, PyAny>;
#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub fn chart_indicator_bars<'py>(
    app: &Obj<'py>,
    symbol: &str,
    period: &str,
    mode: &str,
    days: &Obj<'py>,
    name: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let name = name.call_method0("upper")?;
    let options = PyDict::new(app.py());
    options.set_item(
        "adjustment",
        if name.eq("CHIEF_RESONANCE")? || name.eq("CHIEF_RESONANCE_PANE")? {
            Some("none")
        } else {
            None
        },
    )?;
    app.call_method("bars", (symbol, period, mode, days), Some(&options))
}

#[pyfunction]
pub fn chart_indicator_result<'py>(
    app: &Obj<'py>,
    response: &Obj<'py>,
    name: &Obj<'py>,
    params: &Obj<'py>,
    reset: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let values = (|| {
        app.call_method1(
            "check_inputs",
            (response.get_item("bars")?, name.call_method0("upper")?),
        )?;
        let bars = response.get_item("bars")?;
        let indicator = name.call_method0("upper")?;
        let args = app.getattr("json")?.call_method1("loads", (params,))?;
        app.call_method1("calculate", (bars, indicator, args, reset))
    })()
    .map_err(|e| {
        if e.is_instance_of::<PyValueError>(py) || e.is_instance_of::<PyTypeError>(py) {
            http_error(py, 400, Some(&e.value(py).to_string()))
        } else {
            e
        }
    })?;
    let time = crate::extra_numeric::column(&response.get_item("bars")?, "time")?;
    let out = PyDict::new(py);
    out.set_item("time", time)?;
    out.set_item("values", values)?;
    out.set_item("stale", response.get_item("stale")?)?;
    Ok(out)
}

#[pyfunction]
pub fn formula_message(exc: &Obj<'_>) -> PyResult<String> {
    if exc.is_instance_of::<PySyntaxError>() {
        Ok(format!(
            "第 {} 行：{}",
            exc.getattr("lineno")?,
            exc.getattr("msg")?
        ))
    } else {
        Ok(exc.str()?.to_string())
    }
}
fn validation_error(py: Python<'_>, e: PyErr) -> PyErr {
    if e.is_instance_of::<PySyntaxError>(py) || e.is_instance_of::<PyValueError>(py) {
        match formula_message(e.value(py).as_any()) {
            Ok(message) => http_error(py, 400, Some(&message)),
            Err(err) => err,
        }
    } else {
        e
    }
}

#[pyfunction]
pub fn formula_validation<'py>(
    app: &Obj<'py>,
    request: &Obj<'py>,
    chart: bool,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    (|| {
        let key = if chart {
            Some(app.call_method1(
                "validate",
                (
                    request.getattr("symbol")?,
                    request.getattr("period")?,
                    request.getattr("mode")?,
                ),
            )?)
        } else {
            None
        };
        app.call_method1("validate_code", (request.getattr("code")?,))?;
        app.call_method1("validate_inputs", (request.getattr("inputs")?,))?;
        if let Some(key) = key {
            return Ok(key);
        }
        let out = PyDict::new(py);
        out.set_item("ok", true)?;
        Ok(out.into_any())
    })()
    .map_err(|e| validation_error(py, e))
}

#[pyfunction]
pub fn chart_formula<'py>(
    app: &Obj<'py>,
    code: &Obj<'py>,
    bars: &Obj<'py>,
    inputs: &Obj<'py>,
    worker: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    let ast = py.import("ast")?;
    let ast_name = ast.getattr("Name")?;
    let tree = app.call_method1("validate_code", (code,))?;
    for node in ast.call_method1("walk", (tree,))?.try_iter()? {
        let node = node?;
        if node.is_instance(&ast_name)? && node.getattr("id")?.eq("V")? {
            app.call_method1(
                "check_inputs",
                (bars, "Python 指标", PyList::new(py, ["volume"])?),
            )?;
            break;
        }
    }
    let payload = PyDict::new(py);
    payload.set_item("code", code)?;
    let args = if inputs.is_none() {
        PyDict::new(py).into_any()
    } else {
        inputs.clone()
    };
    payload.set_item("inputs", app.call_method1("validate_inputs", (args,))?)?;
    let rows = PyList::empty(py);
    for row in bars.try_iter()? {
        let row = row?;
        let fields = PyDict::new(py);
        for field in [
            "time",
            "open",
            "high",
            "low",
            "close",
            "volume",
            "session",
            "trade_date",
        ] {
            fields.set_item(field, row.get_item(field)?)?;
        }
        rows.append(fields)?;
    }
    payload.set_item("bars", rows)?;
    let json = app.getattr("json")?;
    let encoded = json
        .call_method1("dumps", (payload,))?
        .call_method1("encode", ("ascii",))?;
    let bytes = app.call_method1(
        "indicator_worker",
        (py.import("sys")?.getattr("executable")?, worker, encoded),
    )?;
    let decoded = bytes.call_method1("decode", ("utf-8",))?;
    let decode_error = json.getattr("JSONDecodeError")?;
    let result = json.call_method1("loads", (decoded,)).map_err(|e| {
        if e.is_instance(py, &decode_error) {
            PyValueError::new_err("Python 指标未返回有效结果")
        } else {
            e
        }
    })?;
    if result.contains("error")? {
        return Err(PyValueError::new_err(result.get_item("error")?.unbind()));
    }
    Ok(result)
}

/// User code continues to run in the isolated indicator worker. Read the
/// cached chart with its adjustment context before taking a worker slot.
#[pyfunction]
pub fn chart_formula_request<'py>(
    app: Obj<'py>,
    request: Obj<'py>,
) -> PyResult<crate::scan_io::ScanRequest> {
    let key = formula_validation(&app, &request, true)?;
    let symbol = key.get_item(0)?;
    let days = app.call_method1("default_history_days", (key.get_item(1)?, &symbol))?;
    let prices = app.call_method1("chart_prices", (symbol, request.getattr("adjustment")?))?;
    let read = app
        .call_method1(
            "scoped_thread",
            (prices, app.getattr("read_bars")?, key, days, 5000),
        )?
        .unbind();
    let app = app.unbind();
    let request = request.unbind();
    Ok(crate::scan_io::ScanRequest::new(move |io| async move {
        let rows = io.wait(read).await?;
        let pending = Python::with_gil(|py| {
            if !rows.bind(py).is_truthy()? {
                return Err(http_error(py, 409, Some("请先加载该图表的 K 线")));
            }
            let app = app.bind(py);
            let request = request.bind(py);
            app.call_method1(
                "limited_thread",
                (
                    app.getattr("python_slots")?,
                    app.getattr("run_python_indicator")?,
                    request.getattr("code")?,
                    rows,
                    request.getattr("inputs")?,
                ),
            )
            .map(Bound::unbind)
        })?;
        io.wait(pending).await.map_err(|e| {
            Python::with_gil(|py| {
                if e.is_instance_of::<PyValueError>(py) {
                    http_error(py, 400, Some(&e.value(py).to_string()))
                } else {
                    e
                }
            })
        })
    }))
}
