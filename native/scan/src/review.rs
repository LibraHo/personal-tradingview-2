use crate::{history::bind_sqlite, history_write::sqlite_error};
use nas_market_storage::review::{self, Window};
use pyo3::prelude::*;
use std::path::PathBuf;

#[pyfunction]
pub fn review_dashboard(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    dates: [String; 6],
    error: &Bound<'_, PyAny>,
) -> PyResult<Option<String>> {
    bind_sqlite(py)?;
    let [day, start, end, previous, month_start, month_end] = dates.each_ref().map(String::as_str);
    py.allow_threads(|| {
        review::dashboard(
            &path,
            market,
            Window {
                day,
                start,
                end,
                previous,
                month_start,
                month_end,
            },
        )
        .map(|report| report.map(|r| r.to_string()))
    })
    .map_err(|e| sqlite_error(error, e))
}

#[pyfunction]
pub fn review_mentions(market: &str, fields: [String; 4]) -> Vec<(String, String)> {
    review::mentions(market, fields.each_ref().map(String::as_str))
}

#[pyfunction]
#[pyo3(signature=(path,market,error,active=None))]
pub fn review_rules(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    error: &Bound<'_, PyAny>,
    active: Option<bool>,
) -> PyResult<Option<String>> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        review::list_rules(&path, market, active).map(|r| r.map(|rows| rows.to_string()))
    })
    .map_err(|e| sqlite_error(error, e))
}

#[pyfunction]
pub fn review_save_rule(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    id: &str,
    title: &str,
    created: f64,
    active: bool,
    revision: i64,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    bind_sqlite(py)?;
    let change = if revision == 0 {
        review::SaveRule::Add { created }
    } else {
        review::SaveRule::Update { revision, active }
    };
    let result = py
        .allow_threads(|| review::save_rule(&path, market, id, title, change))
        .map_err(|e| sqlite_error(error, e))?;
    Ok(rule_response(result))
}

fn rule_response(result: review::RuleResult) -> (u16, String) {
    match result {
        review::RuleResult::Saved(row) => (200, row.to_string()),
        review::RuleResult::Invalid(status, message) => (status, message.to_owned()),
        review::RuleResult::Legacy => (0, String::new()),
    }
}

#[pyfunction]
pub fn review_days(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    start: &str,
    end: &str,
    before: &str,
    limit: usize,
    error: &Bound<'_, PyAny>,
) -> PyResult<Option<String>> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        review::day_page(&path, market, start, end, before, limit).map(|v| v.map(|r| r.to_string()))
    })
    .map_err(|e| sqlite_error(error, e))
}

#[pyfunction]
pub fn review_save_entry(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    date: &str,
    weekly: bool,
    revision: i64,
    body: &str,
    merge: Py<PyAny>,
    clock: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    use nas_market_storage::review_write::{self, Entry};
    bind_sqlite(py)?;
    let entry = Entry {
        path: &path,
        market,
        day: date,
        weekly,
        revision,
        body,
    };
    let result = py
        .allow_threads(|| {
            review_write::write_entry(
                entry,
                |old| Python::with_gil(|py| merge.call1(py, (old,))?.extract::<String>(py)),
                || Python::with_gil(|py| clock.call0(py)?.extract::<f64>(py)),
            )
        })
        .map_err(|e| sqlite_error(error, e))??;
    Ok(rule_response(result))
}

#[pyfunction]
#[pyo3(signature=(path,market,error,symbol=None,kind=None,limit=None,offset=0,export=None))]
pub fn ledger_book(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    error: &Bound<'_, PyAny>,
    symbol: Option<&str>,
    kind: Option<&str>,
    limit: Option<usize>,
    offset: i64,
    export: Option<f64>,
) -> PyResult<Option<String>> {
    use nas_market_storage::ledger::{snapshot, Page};
    bind_sqlite(py)?;
    py.allow_threads(|| {
        snapshot(
            &path,
            Page {
                market,
                symbol,
                kind,
                limit,
                offset,
            },
            export,
        )
        .map(|v| v.map(|r| r.to_string()))
    })
    .map_err(|e| sqlite_error(error, e))
}

#[pyfunction]
#[pyo3(signature=(path,market,id,kind,error,before_day="9999-12-31",before_bar=4611686018427387904,limit=30))]
pub fn ledger_detail(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    id: &str,
    kind: &str,
    error: &Bound<'_, PyAny>,
    before_day: &str,
    before_bar: i64,
    limit: usize,
) -> PyResult<Option<String>> {
    use nas_market_storage::ledger::{detail, Detail};
    let request = match kind {
        "plan" => Detail::Plan,
        "fill" => Detail::Fill,
        "daily" => Detail::Daily(before_day, limit),
        "bars" => Detail::Bars(before_bar, limit),
        "plan_refs" => Detail::References(false),
        "fill_refs" => Detail::References(true),
        _ => {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "unknown ledger record",
            ))
        }
    };
    bind_sqlite(py)?;
    py.allow_threads(|| detail(&path, market, id, request).map(|v| v.map(|r| r.to_string())))
        .map_err(|e| sqlite_error(error, e))
}

#[pyfunction]
pub fn ledger_delete_plan(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    id: &str,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    bind_sqlite(py)?;
    Ok(rule_response(
        py.allow_threads(|| nas_market_storage::ledger_plans::delete(&path, market, id))
            .map_err(|e| sqlite_error(error, e))?,
    ))
}

#[pyfunction]
#[pyo3(signature=(path,market,id,revision,request,fingerprint,fields,uuid4,clock,encode,error))]
pub fn ledger_save_plan(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    id: Option<&str>,
    revision: i64,
    request: Option<&str>,
    fingerprint: &str,
    fields: &str,
    uuid4: Py<PyAny>,
    clock: Py<PyAny>,
    encode: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    use nas_market_storage::ledger_plans::{save, Change};
    bind_sqlite(py)?;
    let change = Change {
        market,
        id,
        revision,
        request,
        fingerprint,
        fields,
    };
    let result = py
        .allow_threads(|| {
            save(
                &path,
                change,
                || {
                    Python::with_gil(|py| {
                        uuid4.call0(py)?.getattr(py, "hex")?.extract::<String>(py)
                    })
                },
                || Python::with_gil(|py| clock.call0(py)?.extract::<String>(py)),
                |v| {
                    Python::with_gil(|py| encode.call1(py, (v.to_string(),))?.extract::<String>(py))
                },
            )
        })
        .map_err(|e| sqlite_error(error, e))??;
    Ok(rule_response(result))
}

#[pyfunction]
#[pyo3(signature=(path,market,fields,account,broker,plan,source,request,fingerprint,uuid4,encode,error))]
pub fn ledger_manual_fill(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    fields: &str,
    account: &str,
    broker: Option<&str>,
    plan: Option<&str>,
    source: &str,
    request: &str,
    fingerprint: &str,
    uuid4: Py<PyAny>,
    encode: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    let op = nas_market_storage::ledger_fills::Change::Manual {
        fields,
        account,
        broker,
        plan,
        source,
        request,
        fingerprint,
    };
    fill_change(py, path, market, op, Some(uuid4), encode, error)
}
#[pyfunction]
pub fn ledger_link_fill(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    plan: &str,
    fill: &str,
    revision: i64,
    unlink: bool,
    encode: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    let op = nas_market_storage::ledger_fills::Change::Link {
        plan,
        fill,
        revision,
        unlink,
    };
    fill_change(py, path, market, op, None, encode, error)
}
fn fill_change(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    op: nas_market_storage::ledger_fills::Change<'_>,
    uuid4: Option<Py<PyAny>>,
    encode: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    bind_sqlite(py)?;
    let result = py
        .allow_threads(|| {
            nas_market_storage::ledger_fills::change(
                &path,
                market,
                op,
                || {
                    Python::with_gil(|py| {
                        uuid4
                            .ok_or_else(|| {
                                pyo3::exceptions::PyRuntimeError::new_err(
                                    "missing fill identifier generator",
                                )
                            })?
                            .call0(py)?
                            .getattr(py, "hex")?
                            .extract::<String>(py)
                    })
                },
                |v| {
                    Python::with_gil(|py| encode.call1(py, (v.to_string(),))?.extract::<String>(py))
                },
            )
        })
        .map_err(|e| sqlite_error(error, e))??;
    Ok(rule_response(result))
}

#[pyfunction]
pub fn ledger_group_review(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    fill: &str,
    body: &str,
    encode: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    fill_change(
        py,
        path,
        market,
        nas_market_storage::ledger_fills::Change::Review { fill, body },
        None,
        encode,
        error,
    )
}
#[pyfunction]
pub fn ledger_reconcile(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    manual: &str,
    broker: &str,
    encode: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    fill_change(
        py,
        path,
        market,
        nas_market_storage::ledger_fills::Change::Reconcile { manual, broker },
        None,
        encode,
        error,
    )
}

#[pyfunction]
#[pyo3(signature=(path,market,account,at,complete,source,rows,fingerprint,timeout,fills,classify,fields,uuid4,encode,error))]
pub fn ledger_archive(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    account: &str,
    at: &str,
    complete: bool,
    source: &str,
    rows: Vec<(String, String, String)>,
    fingerprint: Option<&str>,
    timeout: u64,
    fills: Py<pyo3::types::PyList>,
    classify: Py<PyAny>,
    fields: Py<PyAny>,
    uuid4: Py<PyAny>,
    encode: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, String)> {
    use nas_market_storage::ledger_archive::{save, Execution, Snapshot};
    bind_sqlite(py)?;
    let count = fills.bind(py).len();
    let result = py
        .allow_threads(|| {
            let executions = (0..count).map(|i| {
                Python::with_gil(|py| {
                    let (id, status, broker): (String, String, Py<PyAny>) = classify
                        .call1(py, (fills.bind(py).get_item(i)?,))?
                        .extract(py)?;
                    let fields = &fields;
                    Ok(Execution {
                        id,
                        status,
                        fields: move || {
                            Python::with_gil(|py| {
                                fields.call1(py, (broker,))?.extract::<String>(py)
                            })
                        },
                    })
                })
            });
            let snapshot = Snapshot {
                market,
                account,
                at,
                complete,
                source,
                rows: &rows,
                fingerprint,
            };
            save(
                &path,
                snapshot,
                timeout,
                executions,
                || {
                    Python::with_gil(|py| {
                        uuid4.call0(py)?.getattr(py, "hex")?.extract::<String>(py)
                    })
                },
                |v| {
                    Python::with_gil(|py| encode.call1(py, (v.to_string(),))?.extract::<String>(py))
                },
            )
        })
        .map_err(|e| sqlite_error(error, e))??;
    Ok(rule_response(result))
}

#[pyfunction]
pub fn review_schema() -> (&'static str, Vec<&'static str>) {
    (review::SCHEMA, review::DEFAULT_RULES.to_vec())
}

#[pyfunction]
pub fn ledger_schema() -> Vec<&'static str> {
    nas_market_storage::ledger::schema_statements().collect()
}
