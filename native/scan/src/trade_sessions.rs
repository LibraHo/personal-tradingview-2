//! Python gateway bindings for the Rust operator session and HTTP policy.
use nas_market_trading::gateway::{self, Access, Request, Sessions};
use pyo3::{prelude::*, types::PyDict};

use nas_market_trading::market_gateway;

#[pyfunction]
pub fn market_access(
    method: &str,
    path: &str,
    origin: &str,
    base: &str,
    site: &str,
    trusted: bool,
) -> (u16, &'static str, bool) {
    use market_gateway::Access::*;
    match market_gateway::authorize(method, path, origin, base, site, trusted) {
        Allow => (200, "", false),
        Drawing => (200, "", true),
        Denied(code, detail) => (code, detail, false),
    }
}

#[pyfunction]
pub fn drawing_token(
    py: Python<'_>,
    configured: String,
    path: std::path::PathBuf,
) -> std::io::Result<String> {
    py.allow_threads(|| market_gateway::drawing_token(&configured, &path))
}

#[pyfunction]
pub fn drawing_bearer(header: &str, token: &str) -> PyResult<bool> {
    if !token.is_empty() && (!header.is_ascii() || !token.is_ascii()) {
        return Err(pyo3::exceptions::PyTypeError::new_err(
            "comparing strings with non-ASCII characters is not supported",
        ));
    }
    Ok(market_gateway::bearer_matches(header, token))
}

#[pyfunction]
pub fn public_entry_html(html: &str, lan: &str, public: &str) -> String {
    market_gateway::public_html(html, lan, public)
}

#[pyfunction]
pub fn trading_owner(cookie: &str) -> String {
    gateway::owner(cookie)
}

#[derive(Default)]
#[pyclass]
pub struct TradingSessions(Sessions);

#[pymethods]
impl TradingSessions {
    #[new]
    fn new() -> Self {
        Self::default()
    }
    fn admit(&mut self, now: f64) -> bool {
        self.0.admit(now)
    }
    fn replace(&mut self, owner: String, csrf: String, now: f64) {
        self.0.replace(owner, csrf, now)
    }
    fn valid<'py>(
        &self,
        py: Python<'py>,
        owner: &str,
        now: f64,
    ) -> PyResult<Option<Bound<'py, PyDict>>> {
        let Some(session) = self.0.valid(owner, now) else {
            return Ok(None);
        };
        let result = PyDict::new(py);
        result.set_item("csrf", &session.csrf)?;
        result.set_item("expires", session.expires)?;
        Ok(Some(result))
    }
    fn revoke(&mut self, owner: &str) {
        self.0.revoke(owner)
    }
    fn expire(&mut self, now: f64) {
        self.0.expire(now)
    }

    #[pyo3(signature=(route,length,source,credentials,now))]
    fn authorize(
        &self,
        route: (String, String, String),
        length: Option<u32>,
        source: (String, String, String, bool),
        credentials: (String, String),
        now: f64,
    ) -> (u16, String, Option<String>, bool) {
        let request = Request {
            scheme: &route.0,
            method: &route.1,
            path: &route.2,
            length,
            origin: &source.0,
            host: &source.1,
            public_origin: &source.2,
            cross_site: source.3,
            cookie: &credentials.0,
            csrf: &credentials.1,
        };
        match self.0.authorize(request, now) {
            Access::Public => (200, String::new(), None, false),
            Access::DrawingToken => (200, String::new(), None, true),
            Access::Session(key) => (200, String::new(), Some(key), false),
            Access::Denied(status, message) => (status, message.to_owned(), None, false),
        }
    }
}

#[pyfunction]
pub fn chart_forward(
    group: &str,
    method: &str,
    path: &str,
) -> Option<(
    &'static str,
    usize,
    u32,
    &'static str,
    bool,
    &'static str,
    bool,
)> {
    nas_market_trading::chart_proxy::route(group, method, path).map(|p| {
        (
            p.prefix,
            p.max_bytes,
            p.timeout,
            p.offline,
            p.authorization,
            p.optional_header,
            p.challenge,
        )
    })
}

#[pyfunction]
pub fn chart_review_day(day: &str) -> bool {
    nas_market_trading::chart_proxy::review_day(day)
}
