//! Resolve a trusted deployment setting without opening the selected broker.
//! External plugins must never reuse the OpenD journal or its archive cursors.
use crate::market_routes::attr;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyFrozenSet};

type Obj<'py> = Bound<'py, PyAny>;
type Config<'py> = (Obj<'py>, Obj<'py>, Obj<'py>);

fn setting(getenv: &Obj<'_>) -> PyResult<String> {
    // Match V1: fallback on an empty variable *before* stripping whitespace.
    let read = |name: &str, fallback: &str| -> PyResult<String> {
        let value = getenv.call1((name,))?;
        if value.is_truthy()? {
            value.call_method0("strip")?.extract()
        } else {
            Ok(fallback.to_owned())
        }
    };
    let market = read("MARKET_DATA_PROVIDER", "opend")?;
    let routes = read("MARKET_DATA_ROUTES", "")?;
    let default = if market == "opend" && routes.is_empty() {
        "opend"
    } else {
        "disabled"
    };
    read("BROKER_PROVIDER", default)
}

fn valid_source(source: &str) -> bool {
    (1..=48).contains(&source.len())
        && source.as_bytes()[0].is_ascii_lowercase()
        && source
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
}

#[pyfunction]
fn broker_provider<'py>(
    host: &Obj<'py>,
    injected: &Obj<'py>,
    injected_factory: &Obj<'py>,
) -> PyResult<Config<'py>> {
    let py = host.py();
    let allowed = host.getattr("CAPABILITIES")?;
    let frozen = py.get_type::<PyFrozenSet>();
    let (source, capabilities, factory) = if injected.is_none() {
        let value = setting(&host.getattr("os")?.getattr("getenv")?)?;
        match value.as_str() {
            "disabled" => {
                return Ok((
                    value.into_pyobject(py)?.into_any(),
                    frozen.call0()?,
                    host.getattr("InactiveBroker")?,
                ))
            }
            "opend" => {
                return Ok((
                    value.into_pyobject(py)?.into_any(),
                    allowed,
                    host.call_method0("_opend_factory")?,
                ))
            }
            _ => (),
        }
        let (module, name) = value
            .split_once(':')
            .filter(|(module, name)| !module.is_empty() && !name.is_empty())
            .ok_or_else(|| {
                PyValueError::new_err("BROKER_PROVIDER 须为 opend、disabled 或 module:factory")
            })?;
        let factory = host.call_method1("_external_factory", (module, name))?;
        let source = attr(&factory, "source_id")?.unwrap_or_else(|| py.None().into_bound(py));
        let caps = attr(&factory, "capabilities")?;
        if source.eq("opend")? || source.eq("disabled")? {
            return Err(PyValueError::new_err("外部券商需要独立的 source_id"));
        }
        (source, caps, factory)
    } else {
        let source = attr(injected, "source_id")?.unwrap_or("opend".into_pyobject(py)?.into_any());
        let caps = attr(injected, "capabilities")?.unwrap_or_else(|| allowed.clone());
        (source, Some(caps), injected_factory.clone())
    };
    if !source
        .extract::<String>()
        .as_deref()
        .is_ok_and(valid_source)
    {
        return Err(PyValueError::new_err("券商工厂需要稳定的小写 source_id"));
    }
    let caps = match capabilities {
        Some(values) => frozen.call1((values,))?,
        None => frozen.call0()?,
    };
    if !caps.is_truthy()? || !caps.le(allowed)? || !factory.is_callable() {
        return Err(PyValueError::new_err(
            "券商工厂须声明 trading 或 archive 能力",
        ));
    }
    Ok((source, caps, factory))
}

#[pyfunction]
fn broker_directory<'py>(source: &str, base: &Obj<'py>) -> PyResult<Obj<'py>> {
    if source == "opend" {
        return Ok(base.clone());
    }
    base.div("brokers")?.div(format!("source-{source}"))
}

#[pyfunction]
fn trading_factory<'py>(config: &Obj<'py>, inactive: &Obj<'py>) -> PyResult<Obj<'py>> {
    if config.getattr("capabilities")?.contains("trading")? {
        config.getattr("factory")
    } else {
        Ok(inactive.clone())
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add(
        "BROKER_CAPABILITIES",
        PyFrozenSet::new(module.py(), ["trading", "archive"])?,
    )?;
    module.add_function(wrap_pyfunction!(broker_provider, module)?)?;
    module.add_function(wrap_pyfunction!(broker_directory, module)?)?;
    module.add_function(wrap_pyfunction!(trading_factory, module)?)
}
