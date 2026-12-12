//! Read-only Alpaca transport. Reuse the provider's configured opener to keep
//! proxy, TLS and redirect handling identical across data and reference calls.
use crate::python_db::with_manager;
use chrono::{DateTime, Datelike};
use pyo3::{
    exceptions::{PyOSError, PyRuntimeError, PyValueError},
    prelude::*,
    types::{PyDict, PyString, PyType},
};

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn alpaca_get<'py>(
    provider: &Obj<'py>,
    base: &Obj<'py>,
    path: &Obj<'py>,
    params: &Obj<'py>,
    host: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = provider.py();
    let mut url = base.add(path)?;
    if params.is_truthy()? {
        let query = host.call_method1("urlencode", (params,))?;
        url = url.add("?")?.add(query)?;
    }
    let read = || -> PyResult<Obj<'py>> {
        let opener = provider.getattr("_http")?;
        let args = PyDict::new(py);
        args.set_item("headers", provider.getattr("_headers")?)?;
        let request = host.call_method("Request", (url,), Some(&args))?;
        let options = PyDict::new(py);
        options.set_item("timeout", 20)?;
        let response = opener.call_method("open", (request,), Some(&options))?;
        with_manager(&response, |body| {
            host.getattr("json")?.call_method1("load", (body,))
        })
    };
    match read() {
        Ok(data) => Ok(data),
        Err(e) if e.is_instance(py, &host.getattr("HTTPError")?) => {
            let status = e.value(py).getattr("code")?;
            e.value(py).call_method0("close")?;
            let detail = match status.extract::<u16>() {
                Ok(401) => "凭证无效",
                Ok(403) => "请检查凭证及所选行情 feed 的订阅权限",
                Ok(429) => "已达到请求限额，请稍后刷新",
                _ => "请求失败",
            };
            // Match 'raise ... from None'. Do not include query, headers,
            // response body or the upstream exception in the public message.
            let error = PyValueError::new_err(format!("Alpaca {path} HTTP {status}，{detail}"));
            error.value(py).setattr("__context__", e.value(py))?;
            error.set_cause(py, None);
            Err(error)
        }
        Err(e)
            if e.is_instance_of::<PyOSError>(py)
                || e.is_instance(py, &host.getattr("URLError")?) =>
        {
            let error = PyRuntimeError::new_err("Alpaca 行情服务暂不可达");
            error.value(py).setattr("__context__", e.value(py))?;
            error.set_cause(py, Some(e));
            Err(error)
        }
        Err(e) => Err(e),
    }
}

// Parse the vendor's canonical UTC and numeric-offset timestamps directly.
// Other ISO forms, malformed values and Python subclasses retain the original
// parser's behavior, including its exception type and exact message.
fn vendor_time(raw: &str) -> Option<(i64, u32)> {
    let bytes = raw.as_bytes();
    if bytes.len() < 20 || bytes[10] != b'T' || !raw.is_ascii() {
        return None;
    }
    let end = if raw.ends_with('Z') {
        bytes.len() - 1
    } else {
        let end = bytes.len() - 6;
        if !matches!(bytes[end], b'+' | b'-') || bytes[end + 3] != b':' {
            return None;
        }
        end
    };
    if end != 19 && (!(21..=29).contains(&end) || bytes[19] != b'.') {
        return None;
    }
    let stamp = DateTime::parse_from_rfc3339(raw).ok()?;
    // Leap seconds and dates outside Python's range must use the legacy error path.
    if stamp.timestamp_subsec_micros() >= 1_000_000 || !(2..=9998).contains(&stamp.year()) {
        return None;
    }
    Some((stamp.timestamp(), stamp.timestamp_subsec_micros()))
}

#[pyfunction]
pub fn alpaca_local_time<'py>(
    value: &Obj<'py>,
    clock: &Obj<'py>,
    zone: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    if clock.is_instance_of::<PyType>() {
        if let Some((stamp, microsecond)) = value
            .downcast_exact::<PyString>()
            .ok()
            .and_then(|text| text.to_cow().ok())
            .and_then(|text| vendor_time(&text))
        {
            // zoneinfo supplies the correct DST fold. Avoid floating-point
            // rounding when truncating Alpaca nanoseconds to microseconds.
            let local = clock.call_method1("fromtimestamp", (stamp, zone))?;
            if microsecond == 0 {
                return Ok(local);
            }
            let kw = PyDict::new(value.py());
            kw.set_item("microsecond", microsecond)?;
            return local.call_method("replace", (), Some(&kw));
        }
    }
    let normalized = value.call_method1("replace", ("Z", "+00:00"))?;
    let parsed = clock.call_method1("fromisoformat", (normalized,))?;
    if parsed.getattr("tzinfo")?.is_none() {
        return Err(PyValueError::new_err("Alpaca 行情时间缺少时区"));
    }
    parsed.call_method1("astimezone", (zone,))
}
