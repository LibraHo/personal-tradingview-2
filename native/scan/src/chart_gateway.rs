//! TLS market gateway. The HTTP/ASGI hosts provide byte transport and asynchronous scheduling.
use nas_market_trading::{chart_proxy, gateway};
use pyo3::{exceptions::PyOSError, prelude::*, types::PyDict};

fn failure(py: Python<'_>, code: u16, message: &str) -> PyErr {
    match py
        .import("fastapi")
        .and_then(|m| m.getattr("HTTPException"))
        .and_then(|c| c.call1((code, message)))
    {
        Ok(e) => PyErr::from_value(e),
        Err(e) => e,
    }
}
#[pyclass(frozen)]
pub struct ChartForward {
    route: chart_proxy::Forward,
    method: String,
    path: String,
}
#[pymethods]
impl ChartForward {
    #[new]
    fn new(py: Python<'_>, group: &str, method: String, path: String) -> PyResult<Self> {
        let route = chart_proxy::route(group, &method, &path).ok_or_else(|| {
            failure(
                py,
                404,
                if group == "drawing" {
                    "画线接口不存在"
                } else {
                    "行情接口不存在"
                },
            )
        })?;
        Ok(Self {
            route,
            method,
            path,
        })
    }
    fn request<'py>(
        &self,
        py: Python<'py>,
        upstream: &str,
        request: &Bound<'py, PyAny>,
        body: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if body.len()? > self.route.max_bytes {
            return Err(failure(py, 413, "请求过大"));
        }
        let query = request
            .getattr("url")?
            .getattr("query")?
            .extract::<String>()?;
        let mut url = format!("{upstream}{}{}", self.route.prefix, self.path);
        if !query.is_empty() {
            url.push('?');
            url.push_str(&query)
        }
        let headers = PyDict::new(py);
        headers.set_item("Content-Type", "application/json")?;
        let supplied = request.getattr("headers")?;
        if self.route.authorization {
            headers.set_item(
                "Authorization",
                supplied.call_method1("get", ("authorization", ""))?,
            )?;
        }
        let optional = supplied.call_method1("get", (self.route.optional_header,))?;
        if optional.is_truthy()? {
            headers.set_item(self.route.optional_header, optional)?
        }
        let options = PyDict::new(py);
        if self.method != "GET" {
            options.set_item("data", body)?
        }
        options.set_item("method", &self.method)?;
        options.set_item("headers", headers)?;
        py.import("urllib.request")?
            .getattr("Request")?
            .call((url,), Some(&options))
    }
    fn exchange<'py>(
        &self,
        py: Python<'py>,
        request: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let exceptions = py.import("urllib.error")?;
        let http_error = exceptions.getattr("HTTPError")?;
        let result = (|| -> PyResult<_> {
            let options = PyDict::new(py);
            options.set_item("timeout", self.route.timeout)?;
            let response =
                py.import("urllib.request")?
                    .call_method("urlopen", (request,), Some(&options))?;
            let entered = response.call_method0("__enter__")?;
            let result = entered
                .getattr("status")
                .and_then(|s| Ok((s, entered.call_method0("read")?)));
            match &result {
                Ok(_) => {
                    response.call_method1("__exit__", (py.None(), py.None(), py.None()))?;
                }
                Err(e) => {
                    response
                        .call_method1("__exit__", (e.get_type(py), e.value(py), e.traceback(py)))?;
                }
            }
            result
        })();
        let response = match result {
            Err(e) if e.is_instance(py, &http_error) => {
                let err = e.value(py);
                err.getattr("code")
                    .and_then(|code| Ok((code, err.call_method0("read")?)))
            }
            other => other,
        };
        let (status, bytes) = response.map_err(|e| {
            if e.is_instance_of::<PyOSError>(py) {
                failure(py, 503, self.route.offline)
            } else {
                e
            }
        })?;
        let options = PyDict::new(py);
        options.set_item("status_code", &status)?;
        options.set_item("media_type", "application/json")?;
        if self.route.challenge && status.eq(401)? {
            let headers = PyDict::new(py);
            headers.set_item("WWW-Authenticate", "Bearer")?;
            options.set_item("headers", headers)?;
        }
        py.import("fastapi.responses")?
            .getattr("Response")?
            .call((bytes,), Some(&options))
    }
}

#[pyclass(frozen)]
pub struct GatewayStream {
    key: String,
    sessions: Py<PyAny>,
    clock: Py<PyAny>,
}
#[pymethods]
impl GatewayStream {
    #[new]
    fn new(
        ws: &Bound<'_, PyAny>,
        cookie: &str,
        sessions: Py<PyAny>,
        clock: Py<PyAny>,
    ) -> PyResult<Self> {
        let token = ws
            .getattr("cookies")?
            .call_method1("get", (cookie, ""))?
            .extract::<String>()?;
        Ok(Self {
            key: gateway::owner(&token),
            sessions,
            clock,
        })
    }
    fn admits(
        &self,
        py: Python<'_>,
        ws: &Bound<'_, PyAny>,
        origin: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        let session = self
            .sessions
            .bind(py)
            .call_method1("valid", (&self.key, self.clock.bind(py).call0()?))?;
        if ws.getattr("url")?.getattr("scheme")?.ne("wss")? {
            return Ok(false);
        }
        let headers = ws.getattr("headers")?;
        Ok(origin
            .call1((
                headers.call_method1("get", ("origin",))?,
                headers.call_method1("get", ("host", ""))?,
            ))?
            .is_truthy()?
            && session.is_truthy()?)
    }
    fn connect<'py>(
        &self,
        py: Python<'py>,
        upstream: &str,
        ws: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let query = ws.getattr("url")?.getattr("query")?.extract::<String>()?;
        let url = format!(
            "{}/api/stream?{query}",
            upstream
                .replacen("https://", "wss://", 1)
                .replacen("http://", "ws://", 1)
        );
        let options = PyDict::new(py);
        options.set_item("open_timeout", 10)?;
        options.set_item("max_size", 1 << 20)?;
        py.import("websockets.legacy.client")?
            .call_method("connect", (url,), Some(&options))
    }
    fn forward<'py>(
        &self,
        py: Python<'py>,
        ws: &Bound<'py, PyAny>,
        message: &Bound<'py, PyAny>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        if !self
            .sessions
            .bind(py)
            .call_method1("valid", (&self.key, self.clock.bind(py).call0()?))?
            .is_truthy()?
        {
            return Ok(None);
        }
        Ok(Some(ws.call_method1("send_text", (message,))?))
    }
}
