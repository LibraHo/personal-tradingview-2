//! Market-analysis reference periods, OHLCV frame sampling and indicator evidence.
use pyo3::{
    exceptions::{PyAttributeError, PyKeyError, PyOSError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PySlice},
};
type Obj<'py> = Bound<'py, PyAny>;

/// A local failure is authoritative. Retrying over HTTP can read a different
/// revision of the same chart, or loop back into this service.
#[pyfunction]
pub fn analysis_bars<'py>(app: &Obj<'py>, params: &Obj<'py>) -> PyResult<Obj<'py>> {
    let local = app.getattr("local_bar_reader")?;
    if !local.is_none() {
        return local.call1((params,));
    }
    let base: String = app
        .getattr("os")?
        .call_method1("getenv", ("MARKET_INTERNAL_URL", "http://market:8000"))?
        .extract()?;
    let path = if params.contains("before")? {
        "/api/bars/older"
    } else {
        "/api/bars"
    };
    let query: String = app
        .getattr("parse")?
        .call_method1("urlencode", (params,))?
        .extract()?;
    let url = format!("{}{path}?{query}", base.trim_end_matches('/'));
    app.call_method1("_read_remote", (url, 45))
}

#[pyfunction]
pub fn analysis_periods<'py>(
    chart: &Obj<'py>,
    periods: &Obj<'py>,
) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
    let py = chart.py();
    let cn = !chart
        .getattr("symbol")?
        .call_method1("startswith", ("US.",))?
        .is_truthy()?;
    let period = chart.getattr("period")?;
    let catalog: Vec<String> = periods.extract()?;
    let catalog: Vec<_> = catalog.iter().map(String::as_str).collect();
    let period = period.extract::<String>()?;
    let (higher, defaults) =
        nas_market_settings::analysis::reference_periods(&catalog, cn, &period)
            .ok_or_else(|| PyValueError::new_err("tuple.index(x): x not in tuple"))?;
    Ok((PyList::new(py, higher)?, PyList::new(py, defaults)?))
}

#[pyfunction]
pub fn analysis_recent<'py>(
    app: &Obj<'py>,
    symbol: &Obj<'py>,
    period: &Obj<'py>,
    mode: &Obj<'py>,
    limit: &Obj<'py>,
    adjustment: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    let days = if period.eq("1mo")? {
        limit.add(1)?.mul(31)?
    } else if period.eq("1w")? {
        limit.add(1)?.mul(7)?
    } else {
        let math = py.import("math")?;
        let per = if period.eq("1d")? {
            1_i32.into_pyobject(py)?.into_any()
        } else {
            let minutes = if symbol.call_method1("startswith", ("US.",))?.is_truthy()? {
                390_i32
            } else {
                240_i32
            };
            let numeric = period.get_item(PySlice::new(py, 0, -1, 1))?;
            let width = py.get_type::<PyInt>().call1((numeric,))?;
            math.call_method1("ceil", (minutes.into_pyobject(py)?.as_any().div(width)?,))?
        };
        math.call_method1("ceil", (limit.div(per)?.mul(7)?.div(5)?,))?
            .add(5)?
    };
    let params = PyDict::new(py);
    for (key, val) in [
        ("symbol", symbol),
        ("period", period),
        ("mode", mode),
        ("limit", limit),
        ("days", &days),
    ] {
        params.set_item(key, val)?;
    }
    if adjustment.is_truthy()? {
        params.set_item("adjustment", adjustment)?;
    }
    app.call_method1("read_analysis_bars", (params,))
}

fn last<'py>(rows: &Obj<'py>, count: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = rows.py();
    let slice = py.get_type::<PySlice>().call1((count.neg()?, py.None()))?;
    rows.get_item(slice)
}

#[pyfunction]
pub fn analysis_indicator_snapshot<'py>(
    app: &Obj<'py>,
    rows: &Obj<'py>,
    names: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let result = PyDict::new(py);
    let distinct = py.get_type::<PyDict>().call_method1("fromkeys", (names,))?;
    let slice = PySlice::new(py, -3, isize::MAX, 1);
    for name in distinct.try_iter()? {
        let name = name?;
        let evidence = PyDict::new(py);
        let read = || -> PyResult<()> {
            if !rows.is_truthy()? {
                return Err(PyValueError::new_err("暂无有效 K 线"));
            }
            app.call_method1("check_inputs", (rows, &name))?;
            let values = app.call_method1("calculate", (rows, &name))?;
            let times = PyList::empty(py);
            for bar in rows.get_item(&slice)?.try_iter()? {
                times.append(bar?.get_item("time")?)?;
            }
            evidence.set_item("time", times)?;
            let lines = PyDict::new(py);
            for pair in values.call_method0("items")?.try_iter()? {
                let pair = pair?;
                lines.set_item(pair.get_item(0)?, pair.get_item(1)?.get_item(&slice)?)?;
            }
            evidence.set_item("lines", lines)
        };
        if let Err(error) = read() {
            if !error.is_instance_of::<PyValueError>(py) {
                return Err(error);
            }
            evidence.clear();
            evidence.set_item("issue", error.value(py).str()?)?;
        }
        result.set_item(name, evidence)?;
    }
    Ok(result)
}

fn finite(value: &Obj<'_>, math: &Obj<'_>) -> PyResult<bool> {
    if let Ok(v) = value.downcast_exact::<PyFloat>() {
        return Ok(v.value().is_finite());
    }
    if !value.is_instance_of::<PyInt>() && !value.is_instance_of::<PyFloat>() {
        return Ok(false);
    }
    math.call_method1("isfinite", (value,))?.is_truthy()
}

#[pyfunction]
pub fn analysis_sample<'py>(
    app: &Obj<'py>,
    chart: &Obj<'py>,
    period: &Obj<'py>,
    limit: &Obj<'py>,
    before: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let symbol = chart.getattr("symbol")?;
    let long = app.getattr("LONG")?.contains(period)?;
    let mode = if long || !symbol.call_method1("startswith", ("US.",))?.is_truthy()? {
        pyo3::types::PyString::intern(py, "regular").into_any()
    } else {
        chart.getattr("mode")?
    };
    let item = PyDict::new(py);
    let bars = PyList::empty(py);
    item.set_item("period", period)?;
    item.set_item("mode", &mode)?;
    item.set_item("bars", &bars)?;
    item.set_item("stale", false)?;
    let read = || -> PyResult<()> {
        let names = match chart.getattr("indicators") {
            Err(e) if e.is_instance_of::<PyAttributeError>(py) => PyList::empty(py).into_any(),
            res => res?,
        };
        let basis = if names.contains("CHIEF_RESONANCE_PANE")? {
            pyo3::types::PyString::intern(py, "none").into_any()
        } else {
            chart.getattr("adjustment")?
        };
        let data = if before.is_none() {
            let kwargs = PyDict::new(py);
            if basis.is_truthy()? {
                kwargs.set_item("adjustment", &basis)?;
            }
            app.call_method(
                "recent_bars",
                (&symbol, period, &mode, limit),
                Some(&kwargs),
            )?
        } else {
            let params = PyDict::new(py);
            for (key, val) in [
                ("symbol", &symbol),
                ("period", period),
                ("mode", &mode),
                ("before", before),
                ("limit", limit),
            ] {
                params.set_item(key, val)?;
            }
            if basis.is_truthy()? {
                params.set_item("adjustment", basis)?;
            }
            app.call_method1("read_analysis_bars", (params,))?
        };
        for key in [
            "provider",
            "adjustment",
            "series_revision",
            "has_more",
            "next_before",
        ] {
            if data.contains(key)? {
                item.set_item(key, data.get_item(key)?)?;
            }
        }
        let accepted = PyList::empty(py);
        let columns = app.getattr("COLUMNS")?;
        let math = py.import("math")?;
        for bar in last(&data.get_item("bars")?, limit)?.try_iter()? {
            let bar = bar?;
            if !long
                && (mode.eq("regular")? && !bar.get_item("session")?.eq("regular")?
                    || mode.eq("extended")? && bar.get_item("session")?.eq("overnight")?)
            {
                continue;
            }
            let row = PyList::empty(py);
            for col in columns.try_iter()? {
                row.append(bar.get_item(col?)?)?;
            }
            let mut valid = true;
            for (i, v) in row.iter().enumerate() {
                if !(i + 1 == row.len() && v.is_none()) && !finite(&v, math.as_any())? {
                    valid = false;
                    break;
                }
            }
            if valid {
                bars.append(row)?;
                // Preserve upstream session/calendar evidence through OHLC conversion.
                for (field, key) in [("confirmed","tail_confirmed"),("bar_label","tail_label")] {
                    let value = bar.call_method1("get",(field,))?;
                    if !value.is_none() {
                        item.set_item(key,value)?;
                    } else if item.contains(key)? {
                        item.del_item(key)?;
                    }
                }
                if names.is_truthy()? {
                    let copy = PyDict::new(py);
                    for key in bar.call_method0("keys")?.try_iter()? {
                        let key = key?;
                        copy.set_item(&key, bar.get_item(&key)?)?;
                    }
                    copy.set_item("symbol", &symbol)?;
                    copy.set_item("period", period)?;
                    copy.set_item(
                        "adjustment",
                        bar.call_method1(
                            "get",
                            ("adjustment", data.call_method1("get", ("adjustment",))?),
                        )?,
                    )?;
                    accepted.append(copy)?;
                }
            }
        }
        if names.is_truthy()? {
            if before.is_none() && chart.getattr("methods").is_ok_and(|m| !m.is_none())
                && !accepted.is_empty() && !app.call_method1("closed_tail", (chart, period, &bars, &item))?.is_truthy()? {
                accepted.call_method0("pop")?;
            }
            item.set_item(
                "indicators",
                app.call_method1("indicator_snapshot", (accepted, names))?,
            )?;
        }
        item.set_item("stale", data.call_method1("get", ("stale",))?.is_truthy()?)
    };
    if let Err(error) = read() {
        if error.is_instance_of::<PyOSError>(py)
            || error.is_instance_of::<PyValueError>(py)
            || error.is_instance_of::<PyKeyError>(py)
            || error.is_instance_of::<PyTypeError>(py)
            || error.is_instance(py, &app.getattr("HTTPException")?)
        {
            item.set_item("issue", "行情读取失败")?;
        } else {
            return Err(error);
        }
    }
    if bars.is_empty() && !item.contains("issue")? && !item.contains("has_more")? {
        item.set_item("issue", "暂无有效 K 线")?;
    }
    Ok(item)
}

#[pyfunction]
pub fn analysis_labels(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let labels = PyDict::new(py);
    for (key, value) in nas_market_settings::analysis::LABELS {
        labels.set_item(key, value)?;
    }
    Ok(labels)
}
