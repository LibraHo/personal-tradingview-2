//! Ranked directory snapshot shared across keystrokes until the SQLite version or TTL changes.
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};
use std::collections::{BinaryHeap, HashSet};

type Row = (String, String, String, i64, String, String);

#[pyclass(frozen)]
pub struct SymbolDirectory {
    rows: Vec<Row>,
}

#[pymethods]
impl SymbolDirectory {
    #[new]
    pub(crate) fn new(rows: Vec<Row>) -> Self {
        Self { rows }
    }

    fn search<'py>(
        &self,
        py: Python<'py>,
        query: &str,
        limit: usize,
    ) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        if limit == 0 || query.is_empty() {
            return Ok(out);
        }
        let topic = query.strip_suffix("etf").unwrap_or("");
        let fuzzy = topic.chars().count() >= 2
            && topic
                .chars()
                .all(|c| ('\u{3400}'..='\u{9fff}').contains(&c));
        let ordered = py.allow_threads(|| {
            let mut best = BinaryHeap::new();
            for (code, name, kind, priority, symbol, short) in &self.rows {
                // Market-scoped SQL guarantees the three-byte exchange prefix.
                let ticker = symbol.get(3..).unwrap_or("");
                let rank = if symbol == query || ticker == query {
                    0
                } else if short == query {
                    1
                } else if ticker.starts_with(query) || short.starts_with(query) {
                    2
                } else if short.contains(query) || symbol.contains(query) {
                    3
                } else if kind == "etf" && !topic.is_empty() && short.contains(topic) {
                    4
                } else if kind == "etf" && fuzzy && {
                    let mut letters = short.chars();
                    topic.chars().all(|wanted| letters.any(|c| c == wanted))
                } {
                    5
                } else {
                    continue;
                };
                let hit = (rank, code, *priority, name, kind);
                if best.len() < limit.saturating_add(2) {
                    best.push(hit);
                } else if best.peek().is_some_and(|last| &hit < last) {
                    *best.peek_mut().unwrap() = hit;
                }
            }
            best.into_sorted_vec()
        });
        let mut seen = HashSet::new();
        for (_, code, _, name, kind) in ordered {
            if seen.insert(code) {
                let item = PyDict::new(py);
                item.set_item("symbol", code)?;
                item.set_item("name", name)?;
                item.set_item("kind", kind)?;
                out.append(item)?;
                if seen.len() == limit {
                    break;
                }
            }
        }
        Ok(out)
    }
}
