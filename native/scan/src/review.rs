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
