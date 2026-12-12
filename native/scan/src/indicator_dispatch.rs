//! One parameter catalog for scanner snapshots and browser forms. Vector
//! kernels can decline unusual scalar types without losing V1 arithmetic.
use crate::{
    advanced_lines::advanced_scalar_lines,
    advanced_numeric::{advanced_nine, advanced_parameters},
    extra_numeric::extra_lines,
    sixpulse::sixpulse_lines,
    sixpulse_numeric::{sixpulse_scalar, sixpulse_signal_values},
};
use nas_market_indicators::{extra::Indicator, parameters::advanced_schema};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

type Obj<'py> = Bound<'py, PyAny>;

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(indicator_defaults, module)?)?;
    module.add_function(wrap_pyfunction!(calculate_sixpulse, module)?)?;
    module.add_function(wrap_pyfunction!(calculate_advanced, module)?)?;
    module.add_function(wrap_pyfunction!(calculate_extra, module)?)?;
    Ok(())
}

#[pyfunction]
fn indicator_defaults(py: Python<'_>) -> PyResult<(Bound<'_, PyDict>, Bound<'_, PyDict>)> {
    let schema = advanced_schema();
    let advanced = PyDict::new(py);
    // V1 order is visible in saved parameter JSON. Preserve integer multipliers
    // even though the same controls accept fractional edits in the browser.
    for name in [
        "NINE",
        "MSIGM8",
        "SIXPULSE",
        "SIXPULSE_SIGNAL",
        "KDJ",
        "MFI",
        "KC",
        "SUPERTREND",
        "SAR",
        "STOCHRSI",
        "EXPMA",
        "HMA",
        "DEMA",
        "TEMA",
        "TRIX",
        "PPO",
        "AO",
        "BIAS",
        "ADL",
        "CHO",
        "PVT",
        "BOP",
        "BBW",
        "BBP",
        "AROON",
        "KDJ_CANDLE",
    ] {
        if let Some(alias) = match name {
            "KDJ_CANDLE" => Some("KDJ"),
            "SIXPULSE_SIGNAL" => Some("SIXPULSE"),
            _ => None,
        } {
            advanced.set_item(name, advanced.as_any().get_item(alias)?)?;
            continue;
        }
        let fields = PyDict::new(py);
        if !matches!(name, "NINE" | "ADL" | "PVT" | "BOP") {
            let key = if name == "KDJ" { "KDJ_CANDLE" } else { name };
            for field in schema[key].as_array().expect("indicator fields") {
                let key = field["key"].as_str().expect("indicator key");
                let n = field["value"].as_f64().expect("default number");
                if n.fract() == 0.0 {
                    fields.set_item(key, n as i64)?;
                } else {
                    fields.set_item(key, n)?;
                }
            }
        }
        advanced.set_item(name, fields)?;
    }
    let extra = PyDict::new(py);
    for (name, indicator) in Indicator::ALL {
        extra.set_item(name, indicator.default_period())?;
    }
    Ok((advanced, extra))
}

#[pyfunction]
pub fn calculate_sixpulse<'py>(
    bars: &Obj<'py>,
    params: &Obj<'py>,
    compensated: bool,
) -> PyResult<Bound<'py, PyDict>> {
    if let (Ok(rows), Ok(p)) = (bars.downcast::<PyList>(), params.downcast::<PyDict>()) {
        if let Some(lines) = sixpulse_lines(bars.py(), rows, p, compensated)? {
            return Ok(lines);
        }
    }
    sixpulse_scalar(bars, params)
}

#[pyfunction]
fn calculate_extra<'py>(
    bars: &Obj<'py>,
    name: &Obj<'py>,
    params: &Obj<'py>,
    defaults: &Bound<'py, PyDict>,
    fast: &Obj<'py>,
    compensated: bool,
) -> PyResult<Obj<'py>> {
    let Some(period) = defaults.get_item(name)? else {
        return Ok(bars.py().None().into_bound(bars.py()));
    };
    extra_lines(
        bars,
        &name.extract::<String>()?,
        params,
        period.extract()?,
        fast,
        compensated,
    )
}

#[pyfunction]
fn calculate_advanced<'py>(
    app: &Obj<'py>,
    bars: &Obj<'py>,
    name: &Obj<'py>,
    inputs: &Obj<'py>,
    compensated: bool,
) -> PyResult<Obj<'py>> {
    let py = bars.py();
    let params = advanced_parameters(
        name,
        inputs,
        app.getattr("DEFAULTS")?.downcast()?,
        &app.getattr("signal_settings")?,
    )?;
    if params.is_none() {
        return Ok(params);
    }
    let key = name.extract::<String>()?;
    match key.as_str() {
        "NINE" => return Ok(advanced_nine(bars, &app.getattr("native_nine_turn")?)?.into_any()),
        "MSIGM8" => return app.call_method1("calculate_msigm8", (bars, &params)),
        "SIXPULSE" | "SIXPULSE_SIGNAL" => {
            let values = calculate_sixpulse(bars, &params, compensated)?;
            return Ok(if key == "SIXPULSE_SIGNAL" {
                sixpulse_signal_values(&values, inputs)?
            } else {
                values
            }
            .into_any());
        }
        _ => {}
    }
    let fast = app.getattr("native_advanced")?;
    if !fast.is_none() && bars.is_exact_instance_of::<PyList>() && key != "AROON" {
        let fields = PyList::empty(py);
        for field in [
            "period",
            "fast",
            "slow",
            "signal",
            "smoothK",
            "smoothD",
            "rsiPeriod",
            "atrPeriod",
            "multiplier",
            "stddev",
            "start",
            "increment",
            "maximum",
        ] {
            fields.append(params.call_method1("get", (field, 1))?)?;
        }
        let lines = fast.call1((bars, name, fields, compensated))?;
        if !lines.is_none() {
            if key == "EXPMA" {
                let result = PyDict::new(py);
                for slot in ["fast", "slow"] {
                    result.set_item(
                        format!("EMA{}", params.get_item(slot)?.str()?),
                        lines.get_item(slot)?,
                    )?;
                }
                return Ok(result.into_any());
            }
            return Ok(lines);
        }
    }
    Ok(advanced_scalar_lines(app, bars, &key, &params)?.into_any())
}
