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
    Ok(match result {
        review::RuleResult::Saved(row) => (200, row.to_string()),
        review::RuleResult::Invalid(status, message) => (status, message.to_owned()),
        review::RuleResult::Legacy => (0, String::new()),
    })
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
