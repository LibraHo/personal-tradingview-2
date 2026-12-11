//! Stock and option ticket settings share the gateway's identity-bound trade journal.
use crate::{
    order_numbers::trade_number,
    order_preview::{denied, get},
    protection::stop_config,
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

fn numbers(list: &Bound<'_, PyAny>, label: &str) -> PyResult<Vec<f64>> {
    list.try_iter()?
        .map(|v| trade_number(list.py(), &v?, label, true)?.extract())
        .collect()
}

fn validated<'py>(
    engine: &Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
    error: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = engine.py();
    let quantities = get(value, "quantities")?;
    if !quantities.is_instance_of::<PyList>() || !get(value, "stops")?.is_instance_of::<PyList>() {
        return Err(denied(error, "快捷设置格式不正确"));
    }
    let quantities = numbers(&value.get_item("quantities")?, "快捷股数")?;
    let stops = numbers(&value.get_item("stops")?, "止损比例")?;
    let max = engine.getattr("max_shares")?;
    if !(1..=6).contains(&quantities.len()) || !(1..=5).contains(&stops.len()) {
        return Err(denied(error, "快捷数量或比例超出范围"));
    }
    for q in &quantities {
        if q.fract() != 0. || q.into_pyobject(py)?.gt(&max)? {
            return Err(denied(error, "快捷数量或比例超出范围"));
        }
    }
    if stops.iter().any(|v| *v >= 100.) {
        return Err(denied(error, "快捷数量或比例超出范围"));
    }
    let templates = value.call_method1("get", ("templates", PyList::empty(py)))?;
    if !templates.is_instance_of::<PyList>() || templates.len()? > 8 {
        return Err(denied(error, "最多保存八个命名方案"));
    }
    let normalized = PyList::empty(py);
    for template in templates.try_iter()? {
        let row = template?;
        let config = stop_config(py, &row)?;
        let qty = trade_number(py, &get(&row, "qty")?, "方案股数", true)?;
        let integer = qty.call_method0("__int__")?;
        if qty.ne(&integer)? || qty.gt(&max)? {
            return Err(denied(error, "方案股数须为允许范围内的整股"));
        }
        config.set_item("qty", integer)?;
        normalized.append(config)?;
    }
    // Older clients send stock settings alone. Preserve option presets already saved.
    let previous = engine
        .call_method0("preferences")?
        .call_method1("get", ("option_quantities", vec![1, 2, 5]))?;
    let options = value.call_method1("get", ("option_quantities", previous))?;
    if !options.is_instance_of::<PyList>() || !(1..=6).contains(&options.len()?) {
        return Err(denied(error, "期权快捷数量须为 1 至 6 个正整数"));
    }
    let options = numbers(&options, "期权张数")?;
    for q in &options {
        if q.fract() != 0. || q.into_pyobject(py)?.gt(&max)? || *q > 100. {
            return Err(denied(error, "期权快捷张数超出允许范围"));
        }
    }
    let out = PyDict::new(py);
    out.set_item("quantities", quantities)?;
    out.set_item("stops", stops)?;
    out.set_item("templates", normalized)?;
    out.set_item("option_quantities", options)?;
    Ok(out)
}

#[pyfunction]
#[pyo3(signature=(engine,value=None))]
pub fn trade_presets<'py>(
    engine: &Bound<'py, PyAny>,
    value: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = engine.py();
    let json = py.import("json")?;
    let encoded = if let Some(value) = value {
        let error = py.import("app.trading")?.getattr("TradeError")?;
        let encoded = json.call_method1("dumps", (validated(engine, value, &error)?,))?;
        if encoded.len()? > 12000 {
            return Err(denied(&error, "快捷设置过大"));
        }
        Some(encoded)
    } else {
        None
    };
    let store = engine.call_method0("_log_store")?;
    let row = if store.is_none() {
        engine.call_method1("_preset_row", (encoded,))?
    } else {
        store.call_method1("presets", (encoded,))?
    };
    let result = if row.is_truthy()? {
        json.call_method1("loads", (row.get_item(0)?,))?
    } else {
        let defaults = PyDict::new(py);
        defaults.set_item("quantities", vec![10, 50, 100])?;
        let stops = PyList::empty(py);
        stops.append(1)?;
        stops.append(2.5)?;
        stops.append(3)?;
        defaults.set_item("stops", stops)?;
        defaults.into_any()
    };
    result.call_method1("setdefault", ("option_quantities", vec![1, 2, 5]))?;
    let template = PyDict::new(py);
    template.set_item("name", "开盘 10 股 · 2.5% 止损")?;
    template.set_item("qty", 10)?;
    template.set_item("percent", 2.5)?;
    template.set_item("mode", "STOP")?;
    template.set_item("tolerance", 0)?;
    result.call_method1("setdefault", ("templates", PyList::new(py, [template])?))?;
    Ok(result)
}
