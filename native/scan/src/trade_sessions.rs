//! Python gateway bindings for the Rust operator session and HTTP policy.
use nas_market_trading::gateway::{self, Access, Request};
use pyo3::{prelude::*, types::PyDict};

use nas_market_trading::{market_gateway, session_store::SessionStore};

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
pub fn entry_origin(parts: &Bound<'_, PyAny>) -> PyResult<String> {
    if !parts.getattr("scheme")?.eq("https")?
        || parts.getattr("username")?.is_truthy()?
        || parts.getattr("password")?.is_truthy()?
    {
        return Ok(String::new());
    }
    let Some(host) = parts
        .getattr("hostname")?
        .extract::<Option<String>>()?
        .filter(|name| !name.is_empty())
    else {
        return Ok(String::new());
    };
    let mut origin = if host.contains(':') {
        format!("https://[{host}]")
    } else {
        format!("https://{host}")
    };
    if let Some(port) = parts
        .getattr("port")?
        .extract::<Option<u16>>()?
        .filter(|port| !matches!(port, 0 | 443))
    {
        origin.push_str(&format!(":{port}"));
    }
    Ok(origin)
}

#[pyfunction]
pub fn entry_matches(origin: Option<&str>, host: &str, public: &str) -> bool {
    gateway::browser_origin(origin.unwrap_or_default(), host, public)
}

#[pyfunction]
pub fn entry_trade_url(lan: &str, public: &str, local_host: bool) -> Option<String> {
    market_gateway::trading_url(lan, public, local_host)
}

#[pyfunction]
#[pyo3(signature = (public, symbol, period, mode=None))]
pub fn entry_chart_url(public: &str, symbol: &str, period: &str, mode: Option<&str>) -> String {
    market_gateway::chart_url(symbol, period, mode.unwrap_or_default(), public)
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
pub struct TradingSessions(SessionStore);

#[pymethods]
impl TradingSessions {
    #[new]
    #[pyo3(signature=(directory=None))]
    fn new(directory: Option<std::path::PathBuf>) -> std::io::Result<Self> {
        directory.map_or_else(
            || Ok(Self::default()),
            |p| SessionStore::create(&p).map(Self),
        )
    }
    fn admit(&mut self, now: f64) -> std::io::Result<bool> {
        self.0.update(|s| s.admit(now))
    }
    fn replace(&mut self, owner: String, csrf: String, now: f64) -> std::io::Result<()> {
        self.0.update(|s| s.replace(owner, csrf, now))
    }
    fn valid<'py>(
        &self,
        py: Python<'py>,
        owner: &str,
        now: f64,
    ) -> PyResult<Option<Bound<'py, PyDict>>> {
        let Some(session) = self.0.read(|s| s.valid(owner, now).cloned())? else {
            return Ok(None);
        };
        let result = PyDict::new(py);
        result.set_item("csrf", &session.csrf)?;
        result.set_item("expires", session.expires)?;
        Ok(Some(result))
    }
    fn revoke(&mut self, owner: &str) -> std::io::Result<()> {
        self.0.update(|s| s.revoke(owner))
    }
    fn expire(&mut self, now: f64) -> std::io::Result<()> {
        self.0.update(|s| s.expire(now))
    }

    #[pyo3(signature=(route,length,source,credentials,now))]
    fn authorize(
        &self,
        route: (String, String, String),
        length: Option<u32>,
        source: (String, String, String, bool),
        credentials: (String, String),
        now: f64,
    ) -> std::io::Result<(u16, String, Option<String>, bool)> {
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
        Ok(match self.0.read(|s| s.authorize(request, now))? {
            Access::Public => (200, String::new(), None, false),
            Access::DrawingToken => (200, String::new(), None, true),
            Access::Session(key) => (200, String::new(), Some(key), false),
            Access::Denied(status, message) => (status, message.to_owned(), None, false),
        })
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
