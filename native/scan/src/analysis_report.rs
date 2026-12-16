//! Chart report orchestration shared by synchronous requests and background jobs.
use crate::settings::http_error;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySet},
};
type Obj<'py> = Bound<'py, PyAny>;

// Use completed OHLC ranges only. Preserve the untraded remainder after partial fills.
fn price_gaps<'py>(bars: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
    let py = bars.py();
    let out = PyList::empty(py);
    let mut ranges = Vec::new();
    for row in bars.try_iter()? {
        let row = row?;
        let range = (|| -> PyResult<_> {
            Ok((row.get_item(0)?, row.get_item(2)?.extract::<f64>()?,
                row.get_item(3)?.extract::<f64>()?))
        })();
        ranges.push(range.ok().filter(|(_, h, l)| h.is_finite() && l.is_finite() && h >= l));
    }
    for i in (1..ranges.len()).rev() {
        let (Some((_, ph, pl)), Some((time, h, l))) = (&ranges[i-1], &ranges[i]) else {continue};
        let up = l > ph;
        if !up && h >= pl { continue; }
        let (lo, hi) = if up {(*ph,*l)} else {(*h,*pl)};
        let (mut low, mut high) = (lo, hi);
        for (_, top, bottom) in ranges[i+1..].iter().flatten() {
            if up { high = high.min(*bottom); } else { low = low.max(*top); }
            if low >= high { break; }
        }
        if low >= high && i + 5 < ranges.len() {continue;}
        let gap = PyDict::new(py);
        gap.set_item("time", time)?;
        gap.set_item("direction", if up {"up"} else {"down"})?;
        gap.set_item("original", (lo, hi))?;
        gap.set_item("remaining", (low < high).then_some((low, high)))?;
        out.append(gap)?;
        if out.len() >= 12 {break;}
    }
    Ok(out)
}

fn configured(config: &Obj<'_>) -> PyResult<bool> {
    Ok(
        !nas_market_trading::destination::protocol(&config.get_item(0)?.extract::<String>()?)
            .is_empty()
            && config.get_item(1)?.is_truthy()?
            && config.get_item(2)?.is_truthy()?,
    )
}

fn read_chart<'py>(app: &Obj<'py>, symbol: &str, period: &str, mode: &str) -> PyResult<Obj<'py>> {
    if !app
        .getattr("SYMBOL")?
        .call_method1("fullmatch", (symbol,))?
        .is_truthy()?
    {
        return Err(http_error(app.py(), 422, Some("无效的图表标的")));
    }
    let fields = PyDict::new(app.py());
    fields.set_item("symbol", symbol)?;
    fields.set_item("period", period)?;
    fields.set_item("mode", mode)?;
    app.getattr("Chart")?.call((), Some(&fields))
}

#[pyfunction]
pub fn analysis_options<'py>(
    app: &Obj<'py>,
    symbol: &str,
    period: &str,
    config: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let chart = read_chart(app, symbol, period, "regular")?;
    let periods = app.call_method1("reference_periods", (chart,))?;
    let result = PyDict::new(app.py());
    result.set_item("enabled", configured(&config.call0()?)?)?;
    result.set_item("higher", periods.get_item(0)?)?;
    result.set_item("defaults", periods.get_item(1)?)?;
    result.set_item("indicators", app.getattr("INDICATOR_LABELS")?)?;
    Ok(result)
}

#[pyfunction]
pub fn analysis_fibonacci<'py>(
    app: &Obj<'py>,
    symbol: &str,
    period: &str,
    mode: &str,
) -> PyResult<Bound<'py, PyDict>> {
    let chart = read_chart(app, symbol, period, mode)?;
    let frame = app.call_method1("sample", (chart, period, 80))?;
    if !frame.get_item("bars")?.is_truthy()? {
        return Err(PyErr::from_value(
            app.call_method1("HTTPException", (503, frame.get_item("issue")?))?,
        ));
    }
    let result = PyDict::new(app.py());
    result.set_item(
        "fibonacci",
        app.call_method1("fibonacci_for_frame", (&frame,))?,
    )?;
    result.set_item("stale", frame.get_item("stale")?)?;
    Ok(result)
}

#[pyclass(frozen)]
struct SaveReport {
    archive: Py<PyAny>,
    owner: Py<PyAny>,
    body: Py<PyAny>,
    started: Py<PyAny>,
}

#[pymethods]
impl SaveReport {
    fn __call__<'py>(&self, key: &Obj<'py>, report: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = key.py();
        self.archive.bind(py).call_method1(
            "save",
            (
                self.owner.bind(py),
                key,
                self.body.bind(py),
                self.started.bind(py),
                report,
            ),
        )
    }
}

#[pyfunction]
pub fn analysis_enqueue<'py>(
    app: &Obj<'py>,
    jobs: &Obj<'py>,
    archive: &Obj<'py>,
    analyze: &Obj<'py>,
    body: &Obj<'py>,
    owner: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    // A drawing proposal or a watch draft is transient even when the browser
    // supplies its archive key. Timestamp only full reports before queueing.
    if !owner.is_truthy()?
        || body.getattr("drawing_focus")?.is_truthy()?
        || body.getattr("watch_instruction")?.is_truthy()?
    {
        return jobs.call_method1("submit", (analyze, body));
    }
    let save = Py::new(
        app.py(),
        SaveReport {
            archive: archive.clone().unbind(),
            owner: owner.clone().unbind(),
            body: body.clone().unbind(),
            started: app.call_method0("timestamp")?.unbind(),
        },
    )?;
    jobs.call_method1("submit", (analyze, body, save))
}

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
    let url = config.get_item(1)?;
    let token = config.get_item(2)?;
    let agent = config.get_item(3)?;
    if !configured(&config)? {
        return Err(http_error(py, 409, Some("请先在设置中启用并配置 AI 助手")));
    }
    let ask = || -> PyResult<Obj<'py>> {
        let agent = if agent.is_truthy()? {
            agent.clone()
        } else {
            pyo3::types::PyString::intern(py, "default").into_any()
        };
        let options = PyDict::new(py);
        let protocol =
            nas_market_trading::destination::protocol(&config.get_item(0)?.extract::<String>()?);
        if protocol != "openclaw" {
            options.set_item("protocol", protocol)?;
        }
        py.import("functools")?.call_method(
            "partial",
            (app.getattr("complete")?, &url, &token, agent),
            Some(&options),
        )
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
    let gap_evidence = PyList::empty(py);
    for frame in frames.iter() {
        let bars = app.call_method1("confirmed_bars", (&frame,))?;
        let gaps = price_gaps(&bars)?;
        frame.set_item("price_gaps", &gaps)?;
        let evidence = PyDict::new(py);
        evidence.set_item("period", frame.get_item("period")?)?;
        evidence.set_item("count", bars.len()?)?;
        evidence.set_item("gaps", gaps)?;
        gap_evidence.append(evidence)?;
        frame.set_item("patterns", app.call_method1("pattern_proposals", (bars,))?)?;
    }
    let prompt = app.getattr("PROMPT")?.extract::<String>()? + " 结合各周期 price_gaps 与量价、MACD、缠论结构，说明最近相关缺口的周期、方向、原区间及尚未回补区间 remaining（空表示已补），区分回补与突破确认，无证据不推断。";
    let report = ask()?.call1((prompt, context))?;
    let out = PyDict::new(py);
    out.set_item("analysis", report)?;
    out.set_item("gap_evidence", gap_evidence)?;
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
