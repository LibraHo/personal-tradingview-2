//! Chart report orchestration shared by synchronous requests and background jobs.
use crate::settings::http_error;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySet},
};
type Obj<'py> = Bound<'py, PyAny>;

#[pyclass]
struct OlderFrame {
    app: Py<PyAny>,
    chart: Py<PyAny>,
}
#[pymethods]
impl OlderFrame {
    fn __call__<'py>(
        &self,
        py: Python<'py>,
        before: &Obj<'py>,
        limit: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let body = self.chart.bind(py);
        self.app
            .bind(py)
            .call_method1("sample", (body, body.getattr("period")?, limit, before))
    }
}

#[pyfunction]
pub fn analysis_report<'py>(
    app: &Obj<'py>,
    body: &Obj<'py>,
    config: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    let config = config.call0()?;
    let provider = config.get_item(0)?;
    let url = config.get_item(1)?;
    let token = config.get_item(2)?;
    let agent = config.get_item(3)?;
    if !provider.eq("openclaw")? || !url.is_truthy()? || !token.is_truthy()? {
        return Err(http_error(py, 409, Some("请先在设置中启用并配置 AI 助手")));
    }
    let ask = || -> PyResult<Obj<'py>> {
        let agent = if agent.is_truthy()? {
            agent.clone()
        } else {
            pyo3::types::PyString::intern(py, "default").into_any()
        };
        py.import("functools")?
            .call_method1("partial", (app.getattr("complete")?, &url, &token, agent))
    };
    if body.getattr("watch_instruction")?.is_truthy()? {
        return app.call_method1("watch_draft", (body, ask()?));
    }
    let periods = app.call_method1("reference_periods", (body,))?;
    let higher = periods.get_item(0)?;
    let mut refs = body.getattr("references")?;
    if refs.is_none() {
        refs = periods.get_item(1)?;
    }
    let distinct = py.get_type::<PySet>().call1((&refs,))?;
    let mut valid = distinct.len()? == refs.len()?;
    if valid {
        for p in refs.try_iter()? {
            if !higher.contains(p?)? {
                valid = false;
                break;
            }
        }
    }
    if !valid {
        return Err(http_error(py, 422, Some("请选择不同的更高周期")));
    }
    let period = body.getattr("period")?;
    let primary = app.call_method1("sample", (body, &period, 80))?;
    if !primary.get_item("bars")?.is_truthy()? {
        let issue = primary.get_item("issue")?;
        return Err(http_error(
            py,
            503,
            Some(&format!("主周期{issue}，请稍后重试")),
        ));
    }
    let focus = body.getattr("drawing_focus")?;
    if focus.eq("strokes")? {
        let reader = Py::new(
            py,
            OlderFrame {
                app: app.clone().unbind(),
                chart: body.clone().unbind(),
            },
        )?;
        return app.call_method1("adaptive_strokes", (primary, reader));
    }
    let frames = PyList::new(py, [primary])?;
    for p in higher.try_iter()? {
        let p = p?;
        if refs.contains(&p)? {
            frames.append(app.call_method1("sample", (body, p, 40))?)?;
        }
    }
    let context = PyDict::new(py);
    let symbol = body.getattr("symbol")?;
    context.set_item("symbol", &symbol)?;
    context.set_item("primary", period)?;
    context.set_item("columns", app.getattr("COLUMNS")?)?;
    let utc = app.getattr("timezone")?.getattr("utc")?;
    let at = app.getattr("datetime")?.call_method1("now", (utc,))?;
    let kw = PyDict::new(py);
    kw.set_item("timespec", "seconds")?;
    context.set_item("as_of", at.call_method("isoformat", (), Some(&kw))?)?;
    context.set_item(
        "timezone",
        if symbol.call_method1("startswith", ("US.",))?.is_truthy()? {
            "America/New_York"
        } else {
            "Asia/Shanghai"
        },
    )?;
    context.set_item("frames", &frames)?;
    if focus.is_truthy()? {
        return app.call_method1(
            "drawing_proposals",
            (context, focus, ask()?, body.getattr("extensions")?),
        );
    }
    for frame in frames.iter() {
        let bars = app.call_method1("confirmed_bars", (&frame,))?;
        frame.set_item("patterns", app.call_method1("pattern_proposals", (bars,))?)?;
    }
    let report = ask()?.call1((app.getattr("PROMPT")?, context))?;
    let out = PyDict::new(py);
    out.set_item("analysis", report)?;
    out.set_item("coverage", crate::plan_fill::frame_coverage(&frames)?)?;
    out.set_item("indicators", body.getattr("indicators")?)?;
    Ok(out.into_any())
}

#[pyfunction]
pub fn analysis_watch<'py>(
    body: &Obj<'py>,
    generate: &Obj<'py>,
    plan_model: &Obj<'py>,
    scanner: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = body.py();
    let symbol = body.getattr("symbol")?;
    let market = if symbol.call_method1("startswith", ("US.",))?.is_truthy()? {
        "US"
    } else {
        "CN"
    };
    let facts = PyDict::new(py);
    facts.set_item("instruction", body.getattr("watch_instruction")?)?;
    facts.set_item("symbol", &symbol)?;
    facts.set_item("period", body.getattr("period")?)?;
    facts.set_item("lines", scanner.getattr("LINES")?)?;
    let sorted = py.import("builtins")?.getattr("sorted")?;
    for (key, field) in [("operators", "OPS"), ("periods", "PERIODS")] {
        facts.set_item(key, sorted.call1((scanner.getattr(field)?,))?)?;
    }
    let raw = generate.call1((include_str!("analysis_watch_prompt.txt"), facts))?;
    let parse = || -> PyResult<Obj<'py>> {
        let json = raw
            .call_method0("strip")?
            .call_method1("removeprefix", ("```json",))?
            .call_method1("removeprefix", ("```",))?
            .call_method1("removesuffix", ("```",))?
            .call_method0("strip")?;
        let fields = py.import("json")?.call_method1("loads", (json,))?;
        if !fields.is_instance_of::<PyDict>()
            || !fields.call_method1("get", ("rules",))?.is_truthy()?
        {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "请重新描述触发条件",
            ));
        }
        let scope = PyDict::new(py);
        scope.set_item("kind", "symbols")?;
        scope.set_item("market", market)?;
        scope.set_item("symbols", PyList::new(py, [symbol])?)?;
        fields.set_item("scope", scope)?;
        fields.call_method1(
            "setdefault",
            ("periods", PyList::new(py, [body.getattr("period")?])?),
        )?;
        let plan = plan_model
            .call_method1("model_validate", (&fields,))?
            .call_method0("model_dump")?;
        for rule in fields.get_item("rules")?.try_iter()? {
            let rule = rule?;
            for side in ["left", "right"] {
                let operand = rule.get_item(side)?;
                if operand.get_item("name")?.eq("NUMBER")? && !operand.contains("value")? {
                    return Err(pyo3::exceptions::PyValueError::new_err("缺少比较数值"));
                }
            }
        }
        scanner.call_method1("validate_plan", (plan,))
    };
    parse().map_err(|err| {
        if err.is_instance_of::<pyo3::exceptions::PyValueError>(py)
            || err.is_instance_of::<pyo3::exceptions::PyKeyError>(py)
            || err.is_instance_of::<pyo3::exceptions::PyTypeError>(py)
        {
            let rejected = http_error(
                py,
                422,
                Some("AI 未生成有效的盯盘条件，请补充指标、周期和阈值后重试"),
            );
            rejected.set_cause(py, Some(err));
            rejected
        } else {
            err
        }
    })
}
