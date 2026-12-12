//! Strategy signals use a separate, unauthenticated internal market request.
//! Preserve the deployed Python JSON wire format, including integral quantities.
use crate::agent_client::direct_client;
use pyo3::{
    exceptions::{PyOSError, PyValueError},
    prelude::*,
    types::{PyBytes, PyDict},
};
use std::io::Read;

const UNAVAILABLE: &str = "行情服务暂不可用，策略未下单";
const FAILED: &str = "指标计算失败";

fn exchange(endpoint: &str, body: &[u8], agent: &str) -> Result<(bool, Vec<u8>), ()> {
    let mut response = direct_client(25, agent)
        .post(endpoint)
        .header("Content-Type", "application/json")
        .header("Accept-Encoding", "identity")
        .header("Connection", "close")
        .send(body)
        .map_err(|_| ())?;
    let ok = response.status().is_success();
    let mut data = Vec::new();
    if response
        .body_mut()
        .as_reader()
        .read_to_end(&mut data)
        .is_err()
    {
        if ok {
            return Err(());
        }
        data.clear();
    }
    Ok((ok, data))
}

#[pyfunction]
pub fn strategy_market_evaluate<'py>(
    base: &str,
    config: &Bound<'py, PyAny>,
    lease: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = config.py();
    let base = base.trim_end_matches('/');
    let endpoint = format!("{base}/api/strategy/evaluate");
    let json = py.import("json")?;
    let args = PyDict::new(py);
    args.set_item("config", config)?;
    args.set_item("lease", lease)?;
    let body = json
        .call_method1("dumps", (args,))?
        .call_method0("encode")?;
    let urllib = py.import("urllib.request")?;
    let headers = PyDict::new(py);
    headers.set_item("Content-Type", "application/json")?;
    let request = urllib.call_method1("Request", (&endpoint, &body, headers))?;
    let direct = matches!(base, "http://market:8000" | "http://127.0.0.1:8000")
        && (!urllib
            .call_method0("getproxies")?
            .call_method1("get", ("http",))?
            .is_truthy()?
            || urllib
                .call_method1("proxy_bypass", (request.getattr("host")?,))?
                .is_truthy()?);
    let error = if direct {
        let version = py.version_info();
        let agent = format!("Python-urllib/{}.{}", version.major, version.minor);
        let data = body.downcast::<PyBytes>()?.as_bytes();
        let (ok, response) = py
            .allow_threads(|| exchange(&endpoint, data, &agent))
            .map_err(|_| PyValueError::new_err(UNAVAILABLE))?;
        let value = json.call_method1("loads", (PyBytes::new(py, &response),));
        if ok {
            return value;
        }
        value
    } else {
        // Operator-defined URLs retain their platform proxy and redirect policy.
        let options = PyDict::new(py);
        options.set_item("timeout", 25)?;
        let http_error = py.import("urllib.error")?.getattr("HTTPError")?;
        match urllib.call_method("urlopen", (request,), Some(&options)) {
            Ok(response) => {
                return crate::python_db::with_manager(&response, |opened| {
                    json.call_method1("load", (opened,))
                })
                .map_err(|e| {
                    if e.is_instance_of::<PyOSError>(py) {
                        PyValueError::new_err(UNAVAILABLE)
                    } else {
                        e
                    }
                });
            }
            Err(e) if e.is_instance(py, &http_error) => json.call_method1("load", (e.value(py),)),
            Err(e) if e.is_instance_of::<PyOSError>(py) => {
                return Err(PyValueError::new_err(UNAVAILABLE))
            }
            Err(e) => return Err(e),
        }
    };
    let detail = error.and_then(|value| value.call_method1("get", ("detail", FAILED)));
    Err(match detail {
        Ok(message) => PyValueError::new_err(message.str()?.unbind()),
        Err(_) => PyValueError::new_err(FAILED),
    })
}
