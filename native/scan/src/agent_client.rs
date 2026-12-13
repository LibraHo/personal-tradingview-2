//! Read-only OpenClaw completions. Each call owns its credential, connection
//! and certificate store, including deployments that rotate their private CA.
use crate::settings::http_error;
use pyo3::{
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};
use std::{io::Read, time::Duration};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const LIMIT: usize = 128 * 1024;

#[derive(Clone, Copy)]
enum Failure {
    Permission,
    RateLimit,
    Gateway,
    Invalid,
    Unavailable,
}
impl Failure {
    fn exception(self, py: Python<'_>, direct: bool) -> PyErr {
        let (status, message) = match self {
            Self::Permission => (502, "OpenClaw 凭证或权限无效"),
            Self::RateLimit => (429, "OpenClaw 请求过于频繁，请稍后重试"),
            Self::Gateway => (
                502,
                "OpenClaw 调用失败，请检查网关地址、接口开关和 Agent 配置",
            ),
            Self::Invalid => (502, "OpenClaw 返回的内容无效"),
            Self::Unavailable => (503, "OpenClaw 未及时响应，请稍后重试"),
        };
        http_error(
            py,
            status,
            Some(&if direct {
                message
                    .replace("OpenClaw", "AI 服务")
                    .replace("网关地址、接口开关和 Agent 配置", "模型 ID 和 API 权限")
            } else {
                message.into()
            }),
        )
    }
}

pub(super) fn direct_client(seconds: u64, user_agent: &str) -> ureq::Agent {
    let timeout = Some(Duration::from_secs(seconds));
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(timeout)
        .timeout_per_read(timeout)
        .timeout_per_write(timeout)
        .accept(ureq::config::AutoHeaderValue::None)
        .user_agent(user_agent)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        );
    ureq::Agent::new_with_config(config.build())
}

fn post(
    anthropic: bool,
    endpoint: &str,
    token: &str,
    data: &[u8],
    user_agent: &str,
) -> Result<Vec<u8>, Failure> {
    let agent = direct_client(75, user_agent);
    let request = agent
        .post(endpoint)
        .header("Content-Type", "application/json");
    let request = if anthropic {
        request
            .header("x-api-key", token)
            .header("anthropic-version", "2023-06-01")
    } else {
        request.header("Authorization", format!("Bearer {token}"))
    };
    let mut response = request
        .header("Accept-Encoding", "identity")
        .header("Connection", "close")
        .send(data)
        .map_err(|error| match error {
            ureq::Error::Http(_) | ureq::Error::BadUri(_) => Failure::Invalid,
            _ => Failure::Unavailable,
        })?;
    match response.status().as_u16() {
        200..=299 => {}
        401 | 403 => return Err(Failure::Permission),
        429 => return Err(Failure::RateLimit),
        _ => return Err(Failure::Gateway),
    }
    let mut body = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut body)
        .map_err(|_| Failure::Unavailable)?;
    if body.len() > LIMIT {
        return Err(Failure::Invalid);
    }
    Ok(body)
}

// urllib's persisted endpoint syntax includes empty ports, fragments, bracketed
// IPv6 and legacy error types. These two parsers do not open a socket.
pub(super) fn request_target(py: Python<'_>, endpoint: &str) -> PyResult<String> {
    let direct = endpoint.starts_with("https://api.openai.com/")
        || endpoint.starts_with("https://api.deepseek.com/");
    let req = py
        .import("urllib.request")?
        .call_method1("Request", (endpoint,))?;
    let scheme: String = req.getattr("type")?.extract()?;
    let http = py.import("http.client")?;
    let kind = if scheme == "https" {
        "HTTPSConnection"
    } else {
        "HTTPConnection"
    };
    let parser = http.getattr(kind)?;
    let (host, port): (String, Bound<'_, PyAny>) = parser
        .call_method1("_get_hostport", (&parser, req.getattr("host")?, py.None()))?
        .extract()?;
    parser.call_method1("_validate_host", (&parser, &host))?;
    let mut path: String = req.getattr("selector")?.extract()?;
    if path.is_empty() {
        path.push('/');
    }
    parser.call_method1("_validate_path", (&parser, &path))?;
    if !path.is_ascii() {
        return Err(Failure::Invalid.exception(py, direct));
    }
    let port: u16 = port
        .extract()
        .map_err(|_| Failure::Unavailable.exception(py, direct))?;
    // V1 passes an empty userinfo marker through to DNS as part of the hostname.
    if host.contains('@') {
        return Err(Failure::Unavailable.exception(py, direct));
    }
    let host = if host.contains(':') {
        format!("[{host}]")
    } else if host.is_ascii() {
        host
    } else {
        let bytes = pyo3::types::PyString::new(py, &host)
            .call_method1("encode", ("idna",))
            .map_err(|_| Failure::Invalid.exception(py, direct))?;
        bytes.call_method1("decode", ("ascii",))?.extract()?
    };
    let standard = if scheme == "https" { 443 } else { 80 };
    if port == standard {
        Ok(format!("{scheme}://{host}{path}"))
    } else {
        Ok(format!("{scheme}://{host}:{port}{path}"))
    }
}

#[pyfunction]
#[pyo3(signature=(url,token,agent_id,prompt,context,protocol="openclaw"))]
pub fn agent_complete(
    py: Python<'_>,
    url: &str,
    token: &str,
    agent_id: &str,
    prompt: &Bound<'_, PyAny>,
    context: &Bound<'_, PyAny>,
    protocol: &str,
) -> PyResult<String> {
    // Keep urllib's component interpretation for existing persisted settings.
    let parsed = py
        .import("urllib.parse")?
        .call_method1("urlsplit", (url,))?;
    if !matches!(
        parsed.getattr("scheme")?.extract::<String>()?.as_str(),
        "http" | "https"
    ) || !parsed.getattr("hostname")?.is_truthy()?
        || ["username", "password", "query", "fragment"]
            .iter()
            .any(|name| {
                parsed
                    .getattr(*name)
                    .and_then(|v| v.is_truthy())
                    .unwrap_or(true)
            })
    {
        return Err(http_error(py, 503, Some("请检查 OpenClaw 网关地址")));
    }
    let direct = matches!(protocol, "chat" | "messages");
    let anthropic = protocol == "messages";
    let valid = if direct {
        nas_market_trading::destination::valid_model(agent_id)
    } else {
        (1..=80).contains(&agent_id.len())
            && agent_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    };
    if !valid {
        return Err(http_error(
            py,
            503,
            Some(if direct {
                "请检查模型 ID"
            } else {
                "请检查 OpenClaw Agent ID"
            }),
        ));
    }
    let base = url.trim_end_matches('/');
    let path = if anthropic {
        "/messages"
    } else if direct || base.ends_with("/v1") {
        "/chat/completions"
    } else {
        "/v1/chat/completions"
    };
    let endpoint = format!("{base}{path}");

    // These are the V1 Python JSON wire formats, including non-ASCII text,
    // binary64 spellings and arbitrary precision integer values in the facts.
    let json = py.import("json")?;
    let options = PyDict::new(py);
    options.set_item("ensure_ascii", false)?;
    options.set_item("separators", (",", ":"))?;
    options.set_item("allow_nan", false)?;
    let facts = json.call_method("dumps", (context,), Some(&options))?;
    let messages = PyList::empty(py);
    for (role, content) in [("system", prompt), ("user", &facts)] {
        if anthropic && role == "system" {
            continue;
        }
        let entry = PyDict::new(py);
        entry.set_item("role", role)?;
        entry.set_item("content", content)?;
        messages.append(entry)?;
    }
    let payload = PyDict::new(py);
    if direct {
        payload.set_item("model", agent_id)?;
    } else {
        payload.set_item("model", format!("openclaw/{agent_id}"))?;
        payload.set_item("tool_choice", "none")?;
    }
    if anthropic {
        payload.set_item("system", prompt)?;
        payload.set_item("max_tokens", 8192)?;
    }
    payload.set_item("stream", false)?;

    payload.set_item("messages", messages)?;
    let data: String = json.call_method1("dumps", (payload,))?.extract()?;
    let endpoint = request_target(py, &endpoint)?;
    let version = py.version_info();
    let user_agent = format!("Python-urllib/{}.{}", version.major, version.minor);
    let raw = py
        .allow_threads(|| post(anthropic, &endpoint, token, data.as_bytes(), &user_agent))
        .map_err(|failure| failure.exception(py, direct))?;
    let extract = || -> PyResult<Option<String>> {
        let answer = json.call_method1("loads", (PyBytes::new(py, &raw),))?;
        if anthropic {
            if !answer.get_item("stop_reason")?.eq("end_turn")? {
                return Ok(None);
            }
            let mut text = Vec::new();
            for block in answer.get_item("content")?.try_iter()? {
                let block = block?;
                if block.get_item("type")?.eq("text")? {
                    text.push(block.get_item("text")?.extract::<String>()?);
                }
            }
            let result = text.join("\n").trim().to_owned();
            return Ok((!result.is_empty()).then_some(result));
        }
        let first = answer.get_item("choices")?.get_item(0)?;
        let finished = first.call_method1("get", ("finish_reason",))?;
        if !(finished.is_none() || finished.eq("stop")?) {
            return Ok(None);
        }
        let text: String = first
            .get_item("message")?
            .get_item("content")?
            .call_method0("strip")?
            .extract()?;
        let text = if direct && text.starts_with("<think>") {
            text.split_once("</think>")
                .map(|(_, answer)| answer.trim().to_string())
                .unwrap_or_default()
        } else {
            text
        };
        Ok((!text.is_empty()).then_some(text))
    };
    extract()
        .ok()
        .flatten()
        .ok_or_else(|| Failure::Invalid.exception(py, direct))
}
