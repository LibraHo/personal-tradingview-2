//! Per-application analysis results, retained for polling behind reverse proxies.
use pyo3::{prelude::*, types::PyDict};
use std::collections::VecDeque;

struct Entry {
    id: String,
    result: Option<(f64, Py<PyDict>)>,
}

#[pyclass]
#[derive(Default)]
pub struct AnalysisRegistry {
    entries: VecDeque<Entry>,
}

#[pymethods]
impl AnalysisRegistry {
    #[new]
    fn new() -> Self {
        Self::default()
    }

    fn reserve(&mut self, id: String, now: f64) -> bool {
        self.entries.retain(|job| {
            job.result
                .as_ref()
                .is_none_or(|(expires, _)| *expires > now)
        });
        if self.entries.iter().filter(|j| j.result.is_none()).count() >= 2 {
            return false;
        }
        if self.entries.len() >= 64 {
            if let Some(oldest) = self.entries.iter().position(|j| j.result.is_some()) {
                self.entries.remove(oldest);
            }
        }
        self.entries.push_back(Entry { id, result: None });
        true
    }

    fn discard(&mut self, id: &str) {
        self.entries.retain(|j| j.id != id);
    }

    fn finish(&mut self, id: &str, now: f64, result: Py<PyDict>) {
        if let Some(job) = self.entries.iter_mut().find(|j| j.id == id) {
            job.result = Some((now + 600.0, result));
        }
    }

    fn read<'py>(
        &self,
        py: Python<'py>,
        id: &str,
        now: f64,
    ) -> PyResult<Option<Bound<'py, PyDict>>> {
        let Some(job) = self.entries.iter().find(|j| j.id == id) else {
            return Ok(None);
        };
        match &job.result {
            None => {
                let dict = PyDict::new(py);
                dict.set_item("state", "running")?;
                Ok(Some(dict))
            }
            Some((expires, result)) if *expires > now => Ok(Some(result.bind(py).copy()?)),
            _ => Ok(None),
        }
    }
}
