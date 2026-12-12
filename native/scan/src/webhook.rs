//! Deliver one durable notification. No redirects, automatic retries or credential logging.
use crate::agent_client::{direct_client, request_target};
use pyo3::{
    exceptions::{PyOSError, PyValueError},
    prelude::*,
    types::{PyBytes, PyDict},
};
use std::io::Read;

const ACK_LIMIT: usize = 65536;
enum Response {
    Ok(Vec<u8>),
    Status(u16, String),
}

fn transmit(
    endpoint: &str,
    headers: Vec<(String, String)>,
    data: &[u8],
    agent: &str,
    read: bool,
) -> Result<Response, ()> {
    let mut post = direct_client(15, agent).post(endpoint);
    if !headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("accept-encoding"))
    {
        post = post.header("Accept-Encoding", "identity");
    }
    for (k, v) in headers {
        if !k.eq_ignore_ascii_case("connection") {
            post = post.header(k, v);
        }
    }
    let mut response = post
        .header("Connection", "close")
        .send(data)
        .map_err(|_| ())?;
    let status = response.status();
    if !status.is_success() {
        return Ok(Response::Status(
            status.as_u16(),
            status.canonical_reason().unwrap_or_default().to_string(),
        ));
    }
    let mut buf = Vec::new();
    if read {
        response
            .body_mut()
            .as_reader()
            .take(ACK_LIMIT as u64)
            .read_to_end(&mut buf)
            .map_err(|_| ())?;
    }
    Ok(Response::Ok(buf))
}

#[pyfunction]
pub fn notification_send_webhook(
    py: Python<'_>,
    credentials: &Bound<'_, PyAny>,
    message: &Bound<'_, PyAny>,
    config: &Bound<'_, PyAny>,
    rejected: &Bound<'_, PyAny>,
    proxy_send: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let json = py.import("json")?;
    let payload = PyDict::new(py);
    payload.call_method1(
        "update",
        (config.call_method1("get", ("extra_fields", PyDict::new(py)))?,),
    )?;
    for (field, key) in [("title_field", "title"), ("body_field", "body")] {
        payload.set_item(config.get_item(field)?, message.get_item(key)?)?;
    }
    let form = config.get_item("format")?.eq("form")?;
    let content_type = if form {
        "application/x-www-form-urlencoded; charset=utf-8"
    } else {
        "application/json; charset=utf-8"
    };
    let fields = payload
        .iter()
        .map(|(k, v)| Ok((k.extract::<String>()?, v.extract::<String>()?)))
        .collect::<PyResult<Vec<_>>>();
    let data = if let Ok(fields) = fields {
        let bytes = nas_market_storage::notifications::webhook_payload(&fields, form)
            .map_err(|_| PyValueError::new_err("通知消息编码失败"))?;
        PyBytes::new(py, &bytes).into_any()
    } else {
        // Old custom destinations may have stored non-string extension fields.
        let encoded = if form {
            py.import("urllib.parse")?
                .call_method1("urlencode", (payload,))?
        } else {
            let kwargs = PyDict::new(py);
            kwargs.set_item("ensure_ascii", false)?;
            json.getattr("dumps")?.call((payload,), Some(&kwargs))?
        };
        encoded.call_method0("encode")?
    };
    let url = credentials.get_item("url")?;
    let headers = credentials
        .get_item("headers")?
        .downcast_into::<PyDict>()?
        .copy()?;
    headers.set_item("Content-Type", content_type)?;
    let urllib = py.import("urllib.request")?;
    let options = PyDict::new(py);
    options.set_item("method", "POST")?;
    let request = urllib
        .getattr("Request")?
        .call((&url, &data, headers), Some(&options))?;
    let scheme = request.getattr("type")?;
    let proxy = urllib
        .call_method0("getproxies")?
        .call_method1("get", (&scheme,))?;
    let field = config.get_item("success_field")?;
    let read = field.is_truthy()?;
    let bytes = if proxy.is_truthy()?
        && !urllib
            .call_method1("proxy_bypass", (request.getattr("host")?,))?
            .is_truthy()?
    {
        // System proxy authentication, absolute-form requests and CONNECT keep the platform transport.
        proxy_send.call1((&request, if read { ACK_LIMIT } else { 0 }))?
    } else {
        let endpoint = request_target(py, &url.extract::<String>()?)?;
        let mut wire: Vec<(String, String)> = request.call_method0("header_items")?.extract()?;
        if !wire.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
            wire.push(("Host".into(), request.getattr("host")?.extract()?));
        }
        let version = py.version_info();
        let agent = format!("Python-urllib/{}.{}", version.major, version.minor);
        let body = data.extract::<Vec<u8>>()?;
        match py
            .allow_threads(|| transmit(&endpoint, wire, &body, &agent, read))
            .map_err(|_| PyOSError::new_err("通知请求未完成"))?
        {
            Response::Ok(data) => PyBytes::new(py, &data).into_any(),
            Response::Status(code, reason) => {
                let err = py.import("urllib.error")?.call_method1(
                    "HTTPError",
                    (&url, code, reason, PyDict::new(py), py.None()),
                )?;
                return Err(PyErr::from_value(err));
            }
        }
    };
    if read {
        let mut result = json.call_method1("loads", (bytes,))?;
        for k in field.extract::<String>()?.split('.') {
            result = result
                .downcast::<PyDict>()
                .ok()
                .map(|r| r.get_item(k))
                .transpose()?
                .flatten()
                .ok_or_else(|| PyValueError::new_err("missing acknowledgement field"))?;
        }
        if !result
            .str()?
            .call_method0("lower")?
            .eq(config.get_item("success_value")?.call_method0("lower")?)?
        {
            return Err(PyErr::from_value(
                rejected.call1(("响应字段与配置的成功值不符",))?,
            ));
        }
    }
    Ok(())
}
