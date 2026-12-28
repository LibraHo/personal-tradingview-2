//! Authoring contract shared by scanner jobs, monitor schedules, and the analysis API.
use crate::order_preview::get;
use nas_market_indicators::parameters::{MACD, SCAN_PARAMETERS};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList},
};

// One source for history requirements, warm-up masking and the effective
// parameters frozen in job snapshots. Preserve the V1 order of both maps.
#[pyfunction]
pub fn scan_catalog<'py>(
    base_lines: &Bound<'py, PyDict>,
    indicators: &Bound<'py, PyDict>,
    advanced: &Bound<'py, PyDict>,
) -> PyResult<(Bound<'py, PyDict>, Bound<'py, PyDict>, Bound<'py, PyDict>)> {
    let py = base_lines.py();
    let lines = base_lines.copy()?;
    for (name, indicator) in indicators.iter() {
        let outputs = indicator.get_item("outputs")?;
        let available = PyList::empty(py);
        for (key, node) in outputs.downcast::<PyDict>()?.iter() {
            if !node.is_none() {
                available.append(key)?;
            }
        }
        lines.set_item(name, available)?;
    }
    let periods = PyDict::new(py);
    let params = PyDict::new(py);
    // The V1 audit dictionary puts BOLL after MACD, while the history
    // dictionary puts it before VOLUME. Both are serialized in user exports.
    let mut boll = None;
    for &(name, defaults) in SCAN_PARAMETERS {
        let fields = PyDict::new(py);
        for &(key, value) in defaults {
            fields.set_item(key, value)?;
            if key == "period" {
                periods.set_item(name, value)?;
            }
        }
        if name == "BOLL" {
            boll = Some(fields);
        } else {
            params.set_item(name, fields)?;
        }
    }
    if let Some(fields) = boll {
        params.set_item("BOLL", fields)?;
    }
    params.update(advanced.as_mapping())?;
    Ok((lines, periods, params))
}

fn invalid<T>(detail: &str) -> PyResult<T> {
    Err(PyValueError::new_err(detail.to_owned()))
}
fn among(value: &Bound<'_, PyAny>, choices: &[&str]) -> PyResult<bool> {
    for choice in choices {
        if value.eq(*choice)? {
            return Ok(true);
        }
    }
    Ok(false)
}
fn integer_field(
    record: &Bound<'_, PyAny>,
    name: &str,
    default: i32,
    lo: i32,
    hi: i32,
    message: &str,
) -> PyResult<()> {
    let v = record.call_method1("get", (name, default))?;
    if !v.is_exact_instance_of::<PyInt>() || !v.ge(lo)? || !v.le(hi)? {
        return invalid(message);
    }
    Ok(())
}
fn finite(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(
        (value.is_instance_of::<PyFloat>() || value.is_instance_of::<PyInt>())
            && value.extract::<f64>()?.is_finite(),
    )
}

fn operand(
    plan: &Bound<'_, PyAny>,
    rule: &Bound<'_, PyAny>,
    value: &Bound<'_, PyAny>,
    lines: &Bound<'_, PyAny>,
    catalog: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = plan.py();
    integer_field(value, "offset", 0, 0, 250, "指标历史偏移无效")?;
    let name = get(value, "name")?;
    if name.eq("TREND")? {
        let params = get(value, "params")?;
        if !get(value, "line")?.eq("main")?
            || !params.is_instance_of::<PyDict>()
            || params.len()? != 4
            || !value.call_method1("get", ("scale", 1))?.eq(1)?
        {
            return invalid("趋势线参数无效");
        }
        for k in ["time1", "price1", "time2", "price2"] {
            let x = get(&params, k)?;
            if x.is_instance_of::<PyBool>() || !finite(&x)? || !x.gt(0)? {
                return invalid("趋势线锚点无效");
            }
        }
        if !get(&params, "time1")?.lt(get(&params, "time2")?)? {
            return invalid("趋势线时间必须递增");
        }
        return Ok(());
    }
    if !lines.contains(&name)? {
        return invalid("指标无效");
    }
    if !name.eq("NUMBER")? && !lines.get_item(&name)?.contains(get(value, "line")?)? {
        return invalid("输出线无效");
    }
    let item = catalog.call_method1("get", (&name, PyDict::new(py)))?;
    let market = get(&item, "market")?;
    if market.is_truthy()? {
        let scope = plan.call_method1("get", ("scope", PyDict::new(py)))?;
        let requested = get(&scope, "market")?;
        if !requested.is_none() && !requested.eq(market)? {
            return invalid(&format!("{}仅适用于沪深A股", item.get_item("label")?));
        }
    }
    let period = get(&item, "period")?;
    if period.is_truthy()? {
        let chosen = get(rule, "period")?;
        let periods = if chosen.is_truthy()? {
            PyList::new(py, [chosen])?.into_any()
        } else {
            plan.get_item("periods")?
        };
        for p in periods.try_iter()? {
            if !p?.eq(&period)? {
                let label = period.extract::<String>()?;
                let label = match label.as_str() {
                    "60m" => "1小时",
                    "120m" => "2小时",
                    "1d" => "日线",
                    other => other,
                };
                return invalid(&format!("{}仅适用于{label}周期", item.get_item("label")?));
            }
        }
    }
    let params = value.call_method1("get", ("params", PyDict::new(py)))?;
    for entry in params.call_method0("items")?.try_iter()? {
        let pair = entry?;
        let v = pair.get_item(1)?;
        if v.is_instance_of::<PyBool>()
            || !finite(&v)?
            || !v.gt(0)?
            || !v.le(500)?
            || (!pair.get_item(0)?.eq("stddev")? && !py.get_type::<PyInt>().call1((&v,))?.eq(&v)?)
        {
            return invalid("指标参数无效");
        }
    }
    if name.eq("NUMBER")? && !finite(&get(value, "value")?)? {
        return invalid("数值无效");
    }
    let scale = value.call_method1("get", ("scale", 1))?;
    if !finite(&scale)? || scale.call_method0("__abs__")?.gt(100000)? {
        return invalid("倍数无效");
    }
    Ok(())
}

#[pyfunction]
pub fn scan_validate_plan<'py>(
    p: &Bound<'py, PyAny>,
    periods: &Bound<'py, PyAny>,
    ops: &Bound<'py, PyAny>,
    lines: &Bound<'py, PyAny>,
    catalog: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = p.py();
    if !p.is_instance_of::<PyDict>() {
        return invalid("方案须为对象");
    }
    let scope = p.call_method1("get", ("scope", PyDict::new(py)))?;
    let market = get(&scope, "market")?;
    if !market.is_none() && !among(&market, &["US", "CN"])? {
        return invalid("市场须为 US 或 CN");
    }
    let rules = p.call_method1("get", ("rules", PyList::empty(py)))?;
    if !(1..=12).contains(&rules.len()?) {
        return invalid("需要 1–12 个条件");
    }
    let selected = get(p, "periods")?;
    if !selected.is_truthy()? {
        return invalid("周期无效");
    }
    for period in selected.try_iter()? {
        if !periods.contains(period?)? {
            return invalid("周期无效");
        }
    }
    if !among(&p.call_method1("get", ("join", "all"))?, &["all", "any"])? {
        return invalid("组合无效");
    }
    integer_field(p, "lookback", 1, 1, 50, "回看须为 1–50")?;
    for entry in rules.try_iter()? {
        let r = entry?;
        if !ops.contains(get(&r, "op")?)? {
            return invalid("比较方式无效");
        }
        let rp = get(&r, "period")?;
        if rp.is_truthy()? && !periods.contains(rp)? {
            return invalid("条件周期无效");
        }
        for (key, default, min) in [("offset", 0, 0), ("window", 1, 1), ("min_count", 1, 1)] {
            integer_field(&r, key, default, min, 250, "历史条件参数无效")?;
        }
        let temporal = r.call_method1("get", ("temporal", "current"))?;
        if !among(&temporal, &["current", "all", "any", "count", "streak"])? {
            return invalid("历史条件类型无效");
        }
        let max = get(&r, "max_count")?;
        let min = r.call_method1("get", ("min_count", 1))?;
        if !max.is_none()
            && (!max.is_exact_instance_of::<PyInt>() || !min.le(&max)? || !max.le(250)?)
        {
            return invalid("次数上限无效");
        }
        if temporal.eq("count")? && min.gt(r.call_method1("get", ("window", 1))?)? {
            return invalid("次数不能超过窗口");
        }
        for key in ["left", "right"] {
            operand(
                p,
                &r,
                &r.call_method1("get", (key, PyDict::new(py)))?,
                lines,
                catalog,
            )?;
        }
    }
    Ok(p.clone())
}

#[pyfunction]
pub fn scan_graph_history<'py>(
    py: Python<'py>,
    nodes: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    use pyo3::types::PyString;
    let lengths = PyDict::new(py);
    for node in nodes.try_iter()? {
        let node = node?;
        let op = node.get_item(1)?.extract::<String>()?;
        let args = node.get_item(2)?;
        let mut count = 1;
        for arg in args.try_iter()? {
            let arg = arg?;
            if arg.is_instance_of::<PyString>() {
                count = count.max(lengths.call_method1("get", (&arg, 1))?.extract::<i64>()?);
            }
        }
        let period = || {
            py.get_type::<PyInt>()
                .call1((args.get_item(1)?,))?
                .extract::<i64>()
        };
        count += match op.as_str() {
            "ma" | "sum" | "hhv" | "llv" => period()? - 1,
            "ref" | "filter" => period()?,
            "cross" => 1,
            "session_volume_ratio" => period()? * (args.len()?.saturating_sub(2).max(1) as i64),
            _ => 0,
        };
        lengths.set_item(node.get_item(0)?, count)?;
    }
    Ok(lengths)
}

fn largest<'py>(a: Bound<'py, PyAny>, b: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    Ok(if b.gt(&a)? { b } else { a })
}

#[pyfunction]
pub fn scan_operand_history<'py>(
    o: &Bound<'py, PyAny>,
    bindings: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    use pyo3::IntoPyObjectExt;
    let py = o.py();
    let name = o.get_item("name")?;
    let line = get(o, "line")?;
    let params = o.call_method1("get", ("params", PyDict::new(py)))?;
    let param = |k: &str, default: u16| params.call_method1("get", (k, default));
    let int = |v: Bound<'py, PyAny>| py.get_type::<PyInt>().call1((v,));
    let defaults = bindings.getattr("DEFAULT_PERIODS")?;
    let n =
        int(params.call_method1("get", ("period", defaults.call_method1("get", (&name, 1))?))?)?;
    let catalog = bindings.getattr("TDX_SPEC")?.get_item("indicators")?;
    let count = if catalog.contains(&name)? {
        let output = catalog
            .get_item(&name)?
            .get_item("outputs")?
            .get_item(&line)?;
        bindings
            .getattr("GRAPH_HISTORY")?
            .call_method1("get", (output, 1))?
    } else {
        match name.extract::<String>()?.as_str() {
            "CHANLUN" => 80.into_bound_py_any(py)?,
            "MACD" | "PPO" => int(largest(param("fast", MACD[0])?, param("slow", MACD[1])?)?
                .add(param("signal", MACD[2])?)?)?,
            "TRIX" => {
                let p = int(param("period", 15)?)?.mul(3)?.sub(1)?;
                if line.eq("signal")? {
                    p.add(int(param("signal", 9)?)?.sub(1)?)?
                } else {
                    p
                }
            }
            "SIXPULSE" => {
                let p = bindings.getattr("SIX_DEFAULTS")?.call_method0("copy")?;
                p.call_method1("update", (params,))?;
                let val = |k: &str| p.get_item(k);
                let mut bbi = val("bbi1")?;
                for k in ["bbi2", "bbi3", "bbi4"] {
                    bbi = largest(bbi, val(k)?)?;
                }
                let lines = PyDict::new(py);
                for (k, v) in [
                    ("MACD", val("slow")?.add(val("signal")?)?),
                    ("KDJ", val("kdjPeriod")?),
                    ("RSI", val("rsiSlow")?.add(1)?),
                    ("LWR", val("lwrPeriod")?),
                    ("BBI", bbi),
                    ("MTM", val("mtmSlow")?.add(val("mtmSlowSmooth")?)?),
                ] {
                    lines.set_item(k, v)?;
                }
                let maximum = py
                    .import("builtins")?
                    .getattr("max")?
                    .call1((lines.values(),))?;
                int(lines.call_method1("get", (&line, maximum))?)?
            }
            "KC" => {
                let atr = if line.eq("mid")? {
                    1.into_bound_py_any(py)?
                } else {
                    param("atrPeriod", 10)?
                };
                int(largest(param("period", 20)?, atr)?)?
            }
            "KDJ" => int(param("period", 9)?)?,
            "MFI" | "VORTEX" => int(param("period", 14)?)?.add(1)?,
            "AROON" => int(param("period", 25)?)?.add(1)?,
            "AO" => int(param("slow", 34)?)?,
            "DMI" => n.mul(2)?,
            _ => n,
        }
    };
    count.add(o.call_method1("get", ("offset", 0))?)
}

#[pyfunction]
pub fn scan_rule_history<'py>(
    rule: &Bound<'py, PyAny>,
    bindings: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    use pyo3::IntoPyObjectExt;
    let span = if among(&get(rule, "temporal")?, &["all", "any", "count"])? {
        rule.call_method1("get", ("window", 1))?
    } else {
        1.into_bound_py_any(rule.py())?
    };
    let prior = !among(&rule.get_item("op")?, &["gt", "gte", "lt", "lte", "eq"])?;
    largest(
        scan_operand_history(&rule.get_item("left")?, bindings)?,
        scan_operand_history(&rule.get_item("right")?, bindings)?,
    )?
    .add(i32::from(prior))?
    .add(span)?
    .sub(1)
}
