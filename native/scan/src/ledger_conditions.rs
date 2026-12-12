//! Pydantic handles field types. Rust validates cross-field plan and trade rules.
use nas_market_storage::plan_conditions::{self, DefaultParam};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PySet},
};
type Obj<'py> = Bound<'py, PyAny>;
fn error<T>(msg: &str) -> PyResult<T> {
    Err(PyValueError::new_err(msg.to_owned()))
}

fn trend(params: &Bound<'_, PyDict>, signal: &str, line: &str) -> PyResult<bool> {
    if !matches!(signal, "above" | "below") || line != "main" || params.len() != 4 {
        return Ok(false);
    }
    for key in ["time1", "time2", "price1", "price2"] {
        let Some(v) = params.get_item(key)? else {
            return Ok(false);
        };
        if key.starts_with("time") {
            if !v.is_exact_instance_of::<PyInt>() || !v.gt(0)? || !v.le(8_640_000_000_000i64)? {
                return Ok(false);
            }
        } else if !(v.is_exact_instance_of::<PyInt>() || v.is_exact_instance_of::<PyFloat>())
            || !v.gt(0)?
            || !v.le(f64::MAX)?
        {
            return Ok(false);
        }
    }
    params
        .as_any()
        .get_item("time1")?
        .lt(params.as_any().get_item("time2")?)
}

fn validate_param(key: &str, v: &Obj<'_>) -> PyResult<()> {
    match key {
        "reset" => {
            if !v.eq("session")? && !v.eq("day")? && !v.eq("never")? {
                return error("VWAP 重置方式无效");
            }
        }
        "periods" => {
            let msg = "BBI 周期须为 1–2000 的整数";
            let Ok(list) = v.downcast::<PyList>() else {
                return error(msg);
            };
            if !(1..=12).contains(&list.len()) {
                return error(msg);
            }
            for n in list {
                if !n.is_exact_instance_of::<PyInt>() || !n.ge(1)? || !n.le(2000)? {
                    return error(msg);
                }
            }
        }
        _ => {
            if !(v.is_exact_instance_of::<PyInt>() || v.is_exact_instance_of::<PyFloat>())
                || !v.gt(0)?
                || !v.le(2000)?
                || key != "stddev" && v.extract::<f64>()?.fract() != 0.
            {
                return error("指标周期或倍数无效");
            }
        }
    }
    Ok(())
}

#[pyfunction]
pub fn ledger_condition<'py>(row: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = row.py();
    let kind: String = row.getattr("source")?.extract()?;
    let line: String = row.getattr("line")?.extract()?;
    let signal: String = row.getattr("signal")?.extract()?;
    let params = row.getattr("params")?.downcast_into::<PyDict>()?;
    if kind == "TREND" {
        if !trend(&params, &signal, &line)? {
            return error("趋势线需要两个按时间排列的有效价格锚点和穿越方向");
        }
        return Ok(row.clone());
    }
    let Some(defaults) = plan_conditions::defaults(&kind) else {
        return error("指标、条件或参数不匹配");
    };
    let keys: Vec<String> = params.keys().extract()?;
    let unknown = keys
        .iter()
        .any(|k| !defaults.iter().any(|(key, _)| *key == k));
    if let Some(message) = plan_conditions::signal_error(
        &kind,
        &signal,
        &line,
        row.getattr("threshold")?.extract()?,
        unknown,
    ) {
        return error(message);
    }
    for (key, value) in params.iter() {
        validate_param(&key.extract::<String>()?, &value)?;
    }
    if kind == "SIXPULSE" {
        let normalized = py
            .import("app.advanced_indicators")?
            .call_method1("parameters", (&kind, &params))?;
        row.setattr("params", normalized)?;
    } else {
        let merged = PyDict::new(py);
        for (key, v) in defaults {
            match v {
                DefaultParam::Number(n) => merged.set_item(*key, n)?,
                DefaultParam::Periods => {
                    merged.set_item(*key, PyList::new(py, plan_conditions::BBI_PERIODS)?)?
                }
                DefaultParam::Session => merged.set_item(*key, "session")?,
            }
        }
        merged.update(params.as_mapping())?;
        if kind == "MACD"
            && merged
                .as_any()
                .get_item("fast")?
                .ge(merged.as_any().get_item("slow")?)?
        {
            return error("MACD 慢线周期须大于快线周期");
        }
        row.setattr("params", merged)?;
    }
    Ok(row.clone())
}

#[pyfunction]
pub fn ledger_condition_ids<'py>(row: &Obj<'py>) -> PyResult<Obj<'py>> {
    let strategy: String = row.getattr("strategy")?.extract()?;
    let entry = row.getattr("entry")?.getattr("items")?;
    let exit = row.getattr("exit")?.getattr("items")?;
    if strategy == "limit_up"
        && (entry.is_truthy()?
            || exit.is_truthy()?
            || row
                .getattr("risk")?
                .getattr("defense_reference")?
                .is_truthy()?)
    {
        return error("打板计划使用封板与回封条件");
    }
    if matches!(strategy.as_str(), "news" | "other") && entry.is_truthy()? {
        return error("新闻驱动和其他入场方式使用文字触发条件");
    }
    let ids = PySet::empty(row.py())?;
    for item in entry.try_iter()?.chain(exit.try_iter()?) {
        let id = item?.getattr("id")?;
        if ids.contains(&id)? {
            return error("每个入场和出场条件须使用独立编号");
        }
        ids.add(id)?;
    }
    Ok(row.clone())
}

#[pyfunction]
pub fn ledger_levels<'py>(row: &Obj<'py>) -> PyResult<Obj<'py>> {
    let high = row.getattr("platform_high")?;
    let low = row.getattr("platform_low")?;
    if !high.is_none() && !low.is_none() && high.lt(&low)? {
        return error("前期平台上沿不能低于下沿");
    }
    Ok(row.clone())
}
#[pyfunction]
pub fn ledger_quantity<'py>(row: &Obj<'py>, position: bool) -> PyResult<Obj<'py>> {
    if row.getattr("kind")?.eq("option")?
        && !row
            .getattr("qty")?
            .call_method0("is_integer")?
            .is_truthy()?
    {
        return error(if position {
            "期权持仓须为整数张"
        } else {
            "期权数量须为整数张"
        });
    }
    Ok(row.clone())
}
