//! The trading gateway has exactly one operator and one rolling login-attempt window.
use pyo3::{prelude::*, types::PyDict};
use std::collections::VecDeque;

struct Session {
    owner: String,
    csrf: String,
    expires: f64,
}

#[derive(Default)]
#[pyclass]
pub struct TradingSessions {
    current: Option<Session>,
    attempts: VecDeque<f64>,
}

#[pymethods]
impl TradingSessions {
    #[new]
    fn new() -> Self {
        Self::default()
    }

    fn admit(&mut self, now: f64) -> bool {
        while self.attempts.front().is_some_and(|ts| now - ts > 300.0) {
            self.attempts.pop_front();
        }
        if self.attempts.len() >= 10 {
            return false;
        }
        self.attempts.push_back(now);
        true
    }

    fn replace(&mut self, owner: String, csrf: String, now: f64) {
        self.current = Some(Session {
            owner,
            csrf,
            expires: now + 8.0 * 3600.0,
        });
        self.attempts.clear();
    }

    fn valid<'py>(
        &self,
        py: Python<'py>,
        owner: &str,
        now: f64,
    ) -> PyResult<Option<Bound<'py, PyDict>>> {
        let Some(session) = self
            .current
            .as_ref()
            .filter(|s| s.owner == owner && s.expires > now)
        else {
            return Ok(None);
        };
        let value = PyDict::new(py);
        value.set_item("csrf", &session.csrf)?;
        value.set_item("expires", session.expires)?;
        Ok(Some(value))
    }

    fn revoke(&mut self, owner: &str) {
        if self.current.as_ref().is_some_and(|s| s.owner == owner) {
            self.current = None;
        }
    }

    fn expire(&mut self, now: f64) {
        if self.current.as_ref().is_some_and(|s| s.expires <= now) {
            self.current = None;
        }
    }
}
