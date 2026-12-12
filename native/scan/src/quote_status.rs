//! Public feed status, permission expiry and per-routed-provider retries.
use crate::settings::http_error;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

type Obj<'py> = Bound<'py, PyAny>;

fn attribute<'py>(obj: &Obj<'py>, name: &str) -> PyResult<Obj<'py>> {
    match obj.getattr(name) {
        Err(err) if err.is_instance_of::<pyo3::exceptions::PyAttributeError>(obj.py()) => {
            Ok(obj.py().None().into_bound(obj.py()))
        }
        result => result,
    }
}

#[pyfunction]
pub fn quote_status<'py>(app: &Obj<'py>, market: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    if !market.eq("US")? && !market.eq("CN")? {
        return Err(http_error(py, 400, Some("市场须为 US 或 CN")));
    }
    let data = app.getattr("market_data")?;
    let selected = data.call_method1("for_market", (market,))?;
    let capabilities = PyDict::new(py);
    for cap in app.getattr("CAPABILITIES")?.try_iter()? {
        let cap = cap?;
        let provider = data
            .call_method1("for_market", (market, &cap))?
            .getattr("provider")?;
        let name = cap.extract::<String>()?;
        let method = match name.as_str() {
            "history" => "fetch_bars",
            "live" => "subscribe_bars",
            other => other,
        };
        capabilities.set_item(cap, attribute(&provider, method)?.is_callable())?;
    }
    let meta = data.call_method1("metadata", (market,))?;
    capabilities.set_item("live", meta.get_item("live_supported")?)?;
    let out = PyDict::new(py);
    out.call_method1("update", (&meta,))?;
    out.set_item("capabilities", capabilities)?;
    out.set_item("routes", data.call_method0("route_identities")?)?;
    let bridge = app.getattr("bridge")?;
    let configured = data
        .call_method0("configured_providers")?
        .contains(&bridge)?
        || app
            .call_method0("broker_config")?
            .getattr("source_id")?
            .eq("opend")?;
    out.set_item("opend_configured", configured)?;
    out.set_item("opend_connected", !bridge.getattr("ctx")?.is_none())?;
    let streams = app.getattr("streams")?;
    let error = streams.getattr("last_error")?;
    out.set_item(
        "last_error",
        if error.is_truthy()? {
            error
        } else {
            attribute(&selected.getattr("provider")?, "last_error")?
        },
    )?;
    out.set_item("active_streams", streams.getattr("active")?.len()?)?;
    out.set_item("max_streams", app.getattr("MAX_STREAMS")?)?;
    let permissions = PyDict::new(py);
    for pair in bridge
        .getattr("permission_errors")?
        .call_method0("items")?
        .try_iter()?
    {
        let pair = pair?;
        let key = pair.get_item(0)?;
        let value = pair.get_item(1)?;
        if value
            .get_item("until")?
            .gt(app.getattr("time")?.call_method0("time")?)?
            && data
                .call_method1("for_market", (&key,))?
                .getattr("provider")?
                .is(&bridge)
        {
            permissions.set_item(key, value)?;
        }
    }
    out.set_item("permission_errors", permissions)?;
    Ok(out)
}

#[pyfunction]
pub fn quote_retry<'py>(app: &Obj<'py>, symbol: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let code = symbol.call_method0("upper")?;
    if !app
        .getattr("SYMBOL_RE")?
        .call_method1("fullmatch", (&code,))?
        .is_truthy()?
    {
        return Err(http_error(py, 400, Some("股票代码无效")));
    }
    let routes = app.getattr("market_data")?;
    for capability in ["history", "live", "snapshots"] {
        let provider = routes
            .call_method1("for_market", (&code, capability))?
            .getattr("provider")?;
        let retry = attribute(&provider, "retry")?;
        if retry.is_truthy()? {
            retry.call1((&code,))?;
        }
    }
    let result = PyDict::new(py);
    result.set_item("ok", true)?;
    Ok(result)
}

pub(crate) fn unpack_pair<'py>(data: &Obj<'py>) -> PyResult<(Obj<'py>, Obj<'py>)> {
    let py = data.py();
    // Unpack like the provider's original two-value return contract.
    use pyo3::exceptions::PyValueError;
    let mut pair = match data.try_iter() {
        Err(err)
            if err.is_instance_of::<pyo3::exceptions::PyTypeError>(py)
                && !data.get_type().hasattr("__iter__")?
                && !data.get_type().hasattr("__getitem__")? =>
        {
            return Err(pyo3::exceptions::PyTypeError::new_err(format!(
                "cannot unpack non-iterable {} object",
                data.get_type().name()?
            )));
        }
        result => result?,
    };
    let first = pair
        .next()
        .transpose()?
        .ok_or_else(|| PyValueError::new_err("not enough values to unpack (expected 2, got 0)"))?;
    let second = pair
        .next()
        .transpose()?
        .ok_or_else(|| PyValueError::new_err("not enough values to unpack (expected 2, got 1)"))?;
    if pair.next().transpose()?.is_some() {
        return Err(PyValueError::new_err(
            "too many values to unpack (expected 2)",
        ));
    }
    Ok((first, second))
}

#[pyclass]
pub struct QuoteNames {
    names: Py<PyDict>,
    missing: Py<PyList>,
    prefer_cache: bool,
}

#[pymethods]
impl QuoteNames {
    #[new]
    fn new(py: Python<'_>, prefer_cache: bool) -> Self {
        Self {
            names: PyDict::new(py).unbind(),
            missing: PyList::empty(py).unbind(),
            prefer_cache,
        }
    }

    fn reader<'py>(&self, feed: &Obj<'py>) -> PyResult<(bool, Obj<'py>)> {
        let provider = feed.getattr("provider")?;
        let cached = attribute(&provider, "cached_names")?;
        if self.prefer_cache && cached.is_truthy()? {
            return Ok((true, cached));
        }
        Ok((false, attribute(&provider, "names")?))
    }

    fn collect(&self, group: &Obj<'_>, data: &Obj<'_>, cached: bool) -> PyResult<()> {
        let py = data.py();
        let (found, absent) = if cached {
            unpack_pair(data)?
        } else {
            let absent = PyList::empty(py);
            for code in group.try_iter()? {
                let code = code?;
                if !data.contains(&code)? {
                    absent.append(code)?;
                }
            }
            (data.clone(), absent.into_any())
        };
        self.names.bind(py).call_method1("update", (found,))?;
        self.missing.bind(py).call_method1("extend", (absent,))?;
        Ok(())
    }

    fn result<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let result = PyDict::new(py);
        result.set_item("names", self.names.bind(py))?;
        if self.prefer_cache || !self.missing.bind(py).is_empty() {
            result.set_item("missing", self.missing.bind(py))?;
        }
        Ok(result)
    }
}

#[pyfunction]
pub fn names_request(
    app: Obj<'_>,
    symbols: &Obj<'_>,
    prefer_cache: bool,
) -> PyResult<crate::scan_io::ScanRequest> {
    let codes = crate::quote_http::quote_codes(&app, symbols, true)?;
    let request = QuoteNames::new(app.py(), prefer_cache);
    let batches = app
        .getattr("market_data")?
        .call_method1("batches", (codes, "names"))?
        .try_iter()?
        .unbind();
    let thread = app.getattr("asyncio")?.getattr("to_thread")?.unbind();
    Ok(crate::scan_io::ScanRequest::new(move |io| async move {
        loop {
            let next = Python::with_gil(|py| -> PyResult<_> {
                let Some(batch) = batches.bind(py).clone().next().transpose()? else {
                    return Ok(None);
                };
                let group = batch.get_item(1)?;
                let (cached, reader) = request.reader(&batch.get_item(0)?)?;
                let pending = if reader.is_truthy()? {
                    Some(thread.bind(py).call1((reader, &group))?.unbind())
                } else {
                    None
                };
                Ok(Some((group.unbind(), cached, pending)))
            })?;
            let Some((group, cached, pending)) = next else {
                break;
            };
            let data = match pending {
                Some(wait) => io.wait(wait).await?,
                None => Python::with_gil(|py| PyDict::new(py).into_any().unbind()),
            };
            Python::with_gil(|py| request.collect(group.bind(py), data.bind(py), cached))?;
        }
        Python::with_gil(|py| Ok(request.result(py)?.into_any().unbind()))
    }))
}
