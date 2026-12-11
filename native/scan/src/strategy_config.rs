//! Validate and normalize a declarative strategy before it can be saved or armed.
use crate::{market_data::number, order_preview::get};
use pyo3::{
    exceptions::{PyException, PyValueError},
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList, PySet, PyString},
};

fn invalid<T>(message: &str) -> PyResult<T> {
    Err(PyValueError::new_err(message.to_owned()))
}

fn bounded(value: &Bound<'_, PyAny>, min: f64, max: f64, label: &str) -> PyResult<()> {
    if value.is_instance_of::<PyBool>()
        || !(value.is_instance_of::<PyInt>() || value.is_instance_of::<PyFloat>())
        || !number(value)?.is_finite()
        || !value.ge(min)?
        || !value.le(max)?
    {
        return invalid(&format!("{label}超出允许范围"));
    }
    Ok(())
}

fn integer(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    value.py().get_type::<PyInt>().call1((value,))?.eq(value)
}

fn allowed(value: &Bound<'_, PyAny>, choices: &[&str]) -> PyResult<bool> {
    value.hash()?;
    for choice in choices {
        if value.eq(*choice)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn check_params(params: &Bound<'_, PyAny>) -> PyResult<()> {
    for key in ["period", "fast", "slow", "signal"] {
        if params.contains(key)? {
            let v = params.get_item(key)?;
            bounded(&v, 1., 500., "指标周期")?;
            if !integer(&v)? {
                return invalid("指标周期须为整数");
            }
        }
    }
    if params.contains("periods")? {
        let periods = params.get_item("periods")?;
        if !periods.is_instance_of::<PyList>() || !(1..=8).contains(&periods.len()?) {
            return invalid("BBI 周期须为 1–8 项");
        }
        for v in periods.try_iter()? {
            let v = v?;
            bounded(&v, 1., 500., "BBI 周期")?;
            if !integer(&v)? {
                return invalid("BBI 周期须为整数");
            }
        }
    }
    for key in ["stddev", "multiplier"] {
        if params.contains(key)? {
            bounded(&params.get_item(key)?, 0., 100., key)?
        }
    }
    if !allowed(
        &params.call_method1("get", ("reset", "session"))?,
        &["session", "day", "never"],
    )? {
        return invalid("VWAP 重置方式不正确");
    }
    Ok(())
}

fn sources<'py>(
    api: &Bound<'py, PyModule>,
    sources: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PySet>> {
    let py = api.py();
    let ids = PySet::empty(py)?;
    if !sources.is_instance_of::<PyList>() || !(1..=8).contains(&sources.len()?) {
        return invalid("每个策略使用 1–8 个指标源");
    }
    for source in sources.try_iter()? {
        let source = source?;
        if !source.is_instance_of::<PyDict>() {
            return invalid("指标源须为对象");
        }
        let id = source.call_method1("get", ("id", ""))?;
        let valid = id.downcast::<PyString>().ok().is_some_and(|id| {
            let s = id.to_string_lossy();
            (1..=25).contains(&s.len())
                && s.as_bytes()[0].is_ascii_alphabetic()
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        });
        if !valid || ids.contains(&id)? {
            return invalid("指标源 ID 重复或格式不正确");
        }
        ids.add(id)?;
        let name = get(&source, "name")?;
        let params = source.call_method1("setdefault", ("params", PyDict::new(py)))?;
        if !params.is_instance_of::<PyDict>() {
            return invalid("指标参数须为对象");
        }
        if name.eq("PYTHON")? {
            let code = get(&params, "code")?;
            if !code.is_instance_of::<PyString>() {
                return invalid("请输入 Python 指标代码");
            }
            api.getattr("validate_code")?.call1((code,))?;
            api.getattr("validate_inputs")?
                .call1((params.call_method1("get", ("inputs", PyDict::new(py)))?,))?;
        } else if api.getattr("BUILTINS")?.contains(name)? {
            check_params(&params)?
        } else {
            return invalid("支持内置指标和 Python 指标源");
        }
    }
    Ok(ids)
}

fn reference(value: &Bound<'_, PyAny>, ids: &Bound<'_, PySet>) -> PyResult<()> {
    if !value.is_instance_of::<PyString>() {
        return invalid("条件左侧须为指标输出线");
    }
    if !allowed(value, &["close", "open", "high", "low", "volume"])?
        && !(value.contains(":")?
            && ids.contains(value.call_method1("split", (":", 1))?.get_item(0)?)?)
    {
        return invalid("条件引用了不存在的指标源");
    }
    Ok(())
}

fn conditions(
    config: &Bound<'_, PyAny>,
    ids: &Bound<'_, PySet>,
    ops: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = config.py();
    for side in ["buy", "sell"] {
        let group = config.call_method1("get", (side, PyDict::new(py)))?;
        if !group.is_instance_of::<PyDict>()
            || !allowed(
                &group.call_method1("get", ("join", "all"))?,
                &["all", "any"],
            )?
        {
            return invalid("条件组合方式不正确");
        }
        let rules = group.call_method1("setdefault", ("conditions", PyList::empty(py)))?;
        if !rules.is_instance_of::<PyList>() || rules.len()? > 8 {
            return invalid("每个方向最多 8 个条件");
        }
        for rule in rules.try_iter()? {
            let rule = rule?;
            if !rule.is_instance_of::<PyDict>() {
                return invalid("条件须为对象");
            }
            reference(&get(&rule, "left")?, ids)?;
            if !ops.contains(get(&rule, "op")?)? {
                return invalid("条件运算不支持");
            }
            let right = get(&rule, "right")?;
            if right.is_instance_of::<PyString>() {
                reference(&right, ids)?
            } else {
                bounded(&right, -1e12, 1e12, "比较数值")?
            }
        }
        config.set_item(side, group)?;
    }
    if !config
        .get_item("buy")?
        .get_item("conditions")?
        .is_truthy()?
        && !config
            .get_item("sell")?
            .get_item("conditions")?
            .is_truthy()?
    {
        return invalid("至少配置一个买入或卖出条件");
    }
    Ok(())
}

fn execution<'py>(py: Python<'py>, raw: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
    if !raw.is_instance_of::<PyDict>() {
        return invalid("执行参数须为对象");
    }
    let out = PyDict::new(py);
    out.set_item("qty", 10)?;
    out.set_item("sell_percent", 100)?;
    out.set_item("session", "RTH")?;
    out.set_item("offset_percent", 0.1)?;
    out.set_item("max_deviation", 1)?;
    out.set_item("flat_only", true)?;
    out.set_item("max_executions", 1)?;
    out.call_method1("update", (raw,))?;
    let dict = out.as_any();
    for (key, min, max, label) in [
        ("qty", 1., 100000., "股数"),
        ("sell_percent", 1., 100., "卖出比例"),
        ("offset_percent", 0., 2., "限价偏移"),
        ("max_deviation", 0.01, 5., "价格偏离上限"),
        ("max_executions", 1., 10., "每次授权执行次数"),
    ] {
        bounded(&dict.get_item(key)?, min, max, label)?;
    }
    if !integer(&dict.get_item("qty")?)? || !integer(&dict.get_item("max_executions")?)? {
        return invalid("股数和执行次数须为整数");
    }
    if !dict.get_item("flat_only")?.is_instance_of::<PyBool>() {
        return invalid("空仓限制格式不正确");
    }
    let session = dict.get_item("session")?;
    if !allowed(&session, &["RTH", "ETH", "OVERNIGHT", "ALL"])? {
        return invalid("订单时段不正确");
    }
    let protection = get(dict, "protection")?;
    if protection.is_truthy()? {
        let validate = py.import("app.protection")?.getattr("stop_config")?;
        if !session.eq("RTH")? {
            return invalid("成交后止损方案只支持 RTH");
        }
        match validate.call1((protection,)) {
            Ok(value) => out.set_item("protection", value)?,
            Err(e) if e.is_instance_of::<PyException>(py) => {
                let invalid = PyValueError::new_err(e.value(py).str()?.to_string());
                invalid.set_cause(py, Some(e));
                return Err(invalid);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

#[pyfunction]
pub fn validate_strategy<'py>(
    py: Python<'py>,
    raw: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    if !raw.is_instance_of::<PyDict>()
        || py.import("json")?.call_method1("dumps", (raw,))?.len()? > 24000
    {
        return invalid("策略配置须为不超过 24KB 的对象");
    }
    let config = py.import("copy")?.call_method1("deepcopy", (raw,))?;
    let name = config.call_method1("get", ("name", ""))?;
    if !name.is_instance_of::<PyString>() || !(1..=50).contains(&name.call_method0("strip")?.len()?)
    {
        return invalid("请输入 1–50 字策略名称");
    }
    let symbol = config.call_method1("get", ("symbol", ""))?.str()?;
    let s = symbol.to_string_lossy();
    if !s.strip_prefix("US.").is_some_and(|root| {
        (1..=12).contains(&root.len())
            && root.as_bytes()[0].is_ascii_uppercase()
            && root
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.')
    }) {
        return invalid("第一版策略仅支持美股");
    }
    let api = py.import("app.strategy_rules")?;
    if !api
        .getattr("PERIOD_SECONDS")?
        .contains(get(&config, "period")?)?
    {
        return invalid("策略周期支持 1/5/15/30/60 分钟");
    }
    if !allowed(&get(&config, "mode")?, &["regular", "extended", "all"])? {
        return invalid("行情时段不正确");
    }
    let ids = sources(&api, &get(&config, "sources")?)?;
    conditions(&config, &ids, &api.getattr("OPS")?)?;
    let raw_execution = config.call_method1("setdefault", ("execution", PyDict::new(py)))?;
    config.set_item("execution", execution(py, &raw_execution)?)?;
    let cross = config.call_method1("get", ("cross_session", false))?;
    if !cross.is_instance_of::<PyBool>() {
        return invalid("跨时段开关格式不正确");
    }
    let out = PyDict::new(py);
    for key in [
        "name",
        "symbol",
        "period",
        "mode",
        "sources",
        "buy",
        "sell",
        "execution",
    ] {
        out.set_item(key, config.get_item(key)?)?
    }
    out.set_item("cross_session", cross)?;
    Ok(out)
}
