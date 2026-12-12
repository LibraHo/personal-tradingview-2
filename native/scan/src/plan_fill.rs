//! Draft suggestions for both ledger entry points. No order or plan is written here.
use pyo3::{prelude::*, types::PyDict};

use nas_market_storage::plan_suggestions;

#[pyfunction]
pub fn plan_fill_blanks(body: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    let details = body.getattr("details")?;
    let risk = details.getattr("risk")?;
    let mut blanks = Vec::new();
    for (name, value) in [
        ("title", details.getattr("title")?),
        ("entry_note", details.getattr("entry_note")?),
        ("exit_note", details.getattr("exit_note")?),
        ("risk_note", risk.getattr("note")?),
    ] {
        if !value.call_method0("strip")?.is_truthy()? {
            blanks.push(name.into());
        }
    }
    Ok(blanks)
}

type Suggestions<'py> = (
    Bound<'py, PyDict>,
    Bound<'py, PyAny>,
    Bound<'py, PyAny>,
    Bound<'py, PyAny>,
    &'static str,
);

#[pyfunction]
pub fn plan_fill_fields<'py>(
    market: &str,
    body: &Bound<'py, PyAny>,
    last_close: &Bound<'py, PyAny>,
    blanks: Vec<String>,
    local: bool,
) -> PyResult<Suggestions<'py>> {
    let py = body.py();
    let raw: String = body.call_method0("model_dump_json")?.extract()?;
    let suggestion =
        plan_suggestions::from_json(market, &raw, last_close.extract()?, blanks, local)
            .ok_or_else(|| pyo3::exceptions::PyValueError::new_err("invalid plan draft"))?;
    let fields = PyDict::new(py);
    // An integer close in a sampled bar stays an integer in both the agent facts and the reply.
    let price = |v: Option<f64>| -> PyResult<_> { Ok(v.into_pyobject(py)?.into_any()) };
    let mut entry = price(suggestion.entry)?;
    for (key, value) in suggestion.fields {
        if key == "entry_price" {
            entry = last_close.call_method1("__round__", (8,))?;
            fields.set_item(key, &entry)?;
        } else if let Some(s) = value.as_str() {
            fields.set_item(key, s)?;
        } else {
            fields.set_item(key, value.as_f64())?;
        }
    }
    Ok((
        fields,
        entry,
        price(suggestion.stop)?,
        price(suggestion.target)?,
        suggestion.settlement,
    ))
}

#[pyfunction]
pub fn plan_fill_settlement(fields: &Bound<'_, PyDict>, settlement: &str) -> PyResult<()> {
    if let Some(note) = fields.get_item("exit_note")? {
        if let Some(text) = plan_suggestions::exit_note(&note.extract::<String>()?, settlement) {
            fields.set_item("exit_note", text)?;
        }
    }
    Ok(())
}

use crate::{history::bind_sqlite, history_write::sqlite_error};
use nas_market_storage::plan_fill as journal;
use std::path::PathBuf;

#[pyfunction]
pub fn plan_fill_claim(
    py: Python<'_>,
    path: PathBuf,
    timeout: u64,
    market: &str,
    symbol: &str,
    id: &str,
    server: Py<PyAny>,
    now: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, Option<[String; 4]>)> {
    bind_sqlite(py)?;
    let claim = py
        .allow_threads(|| {
            journal::claim(
                &path,
                timeout,
                market,
                symbol,
                id,
                false,
                || Python::with_gil(|py| server.call0(py)?.extract(py)),
                || Python::with_gil(|py| now.call0(py)?.extract(py)),
            )
        })
        .map_err(|e| sqlite_error(error, e))??;
    Ok(match claim {
        journal::Claim::Started(config) => (200, Some(config)),
        journal::Claim::Duplicate => (409, None),
        journal::Claim::Legacy => (0, None),
    })
}

#[pyfunction]
pub fn plan_fill_finish(
    py: Python<'_>,
    path: PathBuf,
    timeout: u64,
    id: &str,
    status: &str,
    provider: &str,
    message: &str,
    now: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        journal::finish(&path, timeout, id, status, provider, message, || {
            Python::with_gil(|py| now.call0(py)?.extract(py))
        })
    })
    .map_err(|e| sqlite_error(error, e))?
}

#[pyfunction]
#[pyo3(signature=(path,timeout,market,symbol,id,error))]
pub fn plan_fill_history<'py>(
    py: Python<'py>,
    path: PathBuf,
    timeout: u64,
    market: &str,
    symbol: Option<&str>,
    id: Option<&str>,
    error: &Bound<'_, PyAny>,
) -> PyResult<Option<Bound<'py, pyo3::types::PyList>>> {
    bind_sqlite(py)?;
    let Some(table) = py
        .allow_threads(|| journal::history(&path, timeout, market, symbol, id))
        .map_err(|e| sqlite_error(error, e))?
    else {
        return Ok(None);
    };
    let items = pyo3::types::PyList::empty(py);
    for row in table.rows {
        let item = PyDict::new(py);
        for (name, value) in table.names.iter().zip(row) {
            item.set_item(name, crate::job_store::cell(py, value)?)?;
        }
        items.append(item)?;
    }
    Ok(Some(items))
}

#[pyfunction]
pub fn plan_fill_stale(rows: &Bound<'_, pyo3::types::PyList>, cutoff: &str) -> PyResult<()> {
    for row in rows.iter() {
        if row.get_item("status")?.eq("running")? && row.get_item("started")?.lt(cutoff)? {
            row.set_item("status", "unknown")?;
            row.set_item("error", "服务尚未记录完成结果，可重新查询")?;
        }
    }
    Ok(())
}

/// Keep every frame in request order, including an empty or stale higher period.
#[pyfunction]
pub fn plan_fill_coverage<'py>(
    frames: &Bound<'py, pyo3::types::PyList>,
    close_index: usize,
) -> PyResult<(Bound<'py, pyo3::types::PyList>, Bound<'py, PyAny>)> {
    let result = frame_coverage(frames)?;
    let first = frames.get_item(0)?.get_item("bars")?;
    Ok((result, first.get_item(-1)?.get_item(close_index)?))
}

pub(super) fn frame_coverage<'py>(
    frames: &Bound<'py, pyo3::types::PyList>,
) -> PyResult<Bound<'py, pyo3::types::PyList>> {
    let py = frames.py();
    let result = pyo3::types::PyList::empty(py);
    for frame in frames.iter() {
        let row = PyDict::new(py);
        let bars = frame.get_item("bars")?;
        for key in ["period", "mode"] {
            row.set_item(key, frame.get_item(key)?)?;
        }
        let n = bars.len()?;
        row.set_item("count", n)?;
        row.set_item(
            "last",
            if n > 0 {
                bars.get_item(n - 1)?.get_item(0)?
            } else {
                py.None().into_bound(py)
            },
        )?;
        row.set_item("stale", frame.get_item("stale")?)?;
        row.set_item("issue", frame.call_method1("get", ("issue",))?)?;
        result.append(row)?;
    }
    Ok(result)
}

#[pyfunction]
pub fn plan_fill_facts<'py>(
    market: &str,
    body: &Bound<'py, PyAny>,
    frames: &Bound<'py, PyAny>,
    columns: &Bound<'py, PyAny>,
    fibonacci: &Bound<'py, PyAny>,
    settlement: &str,
    prices: &Bound<'py, pyo3::types::PyTuple>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = body.py();
    let out = PyDict::new(py);
    let details = body.getattr("details")?;
    out.set_item("symbol", body.getattr("symbol")?)?;
    out.set_item("market", market)?;
    for key in ["period", "side"] {
        out.set_item(key, body.getattr(key)?)?;
    }
    out.set_item("strategy", details.getattr("strategy")?)?;
    let except = PyDict::new(py);
    except.set_item("exclude", pyo3::types::PySet::new(py, ["id"])?)?;
    for key in ["entry", "exit"] {
        let group = details.getattr(key)?;
        let content = PyDict::new(py);
        content.set_item("join", group.getattr("join")?)?;
        let items = pyo3::types::PyList::empty(py);
        for condition in group.getattr("items")?.try_iter()? {
            items.append(condition?.call_method("model_dump", (), Some(&except))?)?;
        }
        content.set_item("items", items)?;
        out.set_item(key, content)?;
    }
    out.set_item(
        "levels",
        details.getattr("levels")?.call_method0("model_dump")?,
    )?;
    out.set_item("settlement", settlement)?;
    out.set_item("ohlcv_columns", columns)?;
    out.set_item("frames", frames)?;
    out.set_item("fibonacci", fibonacci)?;
    out.set_item(
        "timezone",
        if market == "CN" {
            "Asia/Shanghai"
        } else {
            "America/New_York"
        },
    )?;
    for (i, key) in ["entry_price", "stop", "take_profit", "last_close"]
        .iter()
        .enumerate()
    {
        out.set_item(*key, prices.get_item(i)?)?;
    }
    Ok(out)
}
