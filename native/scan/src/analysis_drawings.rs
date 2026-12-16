//! Assemble chart drawings only from observed prices, confirmed swings and
//! computed pattern edges. A model may select bar indices but never prices.
use crate::{
    analysis_price_tests::{analysis_price_levels, analysis_price_ranges},
    analysis_strokes::{analysis_pivots, analysis_stroke_points, analysis_swing_points},
    analysis_windows::{analysis_confirmed_bars, analysis_retracement, analysis_stroke_preview},
    settings::http_error,
};
use nas_market_trading::sha256_hex;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySlice, PyString, PyTuple},
    IntoPyObjectExt,
};
type Obj<'py> = Bound<'py, PyAny>;
type Dict<'py> = Bound<'py, PyDict>;
type List<'py> = Bound<'py, PyList>;

fn fmt(value: &Obj<'_>, spec: &str) -> PyResult<String> {
    value.call_method1("__format__", (spec,))?.extract()
}
fn anchor<'py>(time: Obj<'py>, price: Obj<'py>) -> PyResult<Obj<'py>> {
    let point = PyDict::new(time.py());
    point.set_item("time", time)?;
    point.set_item("price", price)?;
    Ok(point.into_any())
}
#[pyfunction]
pub fn analysis_point<'py>(row: &Obj<'py>, column: usize) -> PyResult<Obj<'py>> {
    anchor(row.get_item(0)?, row.get_item(column)?)
}

fn geometry<'py>(kind: &str, points: &List<'py>) -> PyResult<Dict<'py>> {
    let py = points.py();
    let shape = PyDict::new(py);
    shape.set_item("kind", kind)?;
    shape.set_item("points", points)?;
    // V1 hashes sorted JSON including its spaces and integer/float spelling.
    let opts = PyDict::new(py);
    opts.set_item("sort_keys", true)?;
    let json: String = py
        .import("json")?
        .call_method("dumps", (&shape,), Some(&opts))?
        .extract()?;
    let digest = sha256_hex(json.as_bytes());
    let out = PyDict::new(py);
    out.set_item("id", format!("ai-{}", &digest[..20]))?;
    out.update(shape.as_mapping())?;
    Ok(out)
}

#[pyfunction(signature=(kind,*anchors))]
pub fn analysis_geometry<'py>(kind: &str, anchors: &Bound<'py, PyTuple>) -> PyResult<Dict<'py>> {
    geometry(kind, &PyList::new(anchors.py(), anchors.iter())?)
}

fn horizontal<'py>(bars: &Obj<'py>, index: usize, column: usize) -> PyResult<Dict<'py>> {
    let pt = analysis_point(&bars.get_item(index)?, column)?;
    geometry("horizontal", &PyList::new(bars.py(), [pt])?)
}
fn group<'py>(
    id: &str,
    label: &str,
    evidence: &str,
    lines: Vec<Dict<'py>>,
    py: Python<'py>,
) -> PyResult<Dict<'py>> {
    let out = PyDict::new(py);
    out.set_item("id", id)?;
    out.set_item("label", label)?;
    out.set_item("evidence", evidence)?;
    if !lines.is_empty() {
        out.set_item("lines", lines)?;
    }
    Ok(out)
}

#[pyfunction]
pub fn level_candidates<'py>(bars: &Obj<'py>, reference: &Obj<'py>) -> PyResult<List<'py>> {
    let py = bars.py();
    let out = PyList::empty(py);
    for hit in analysis_price_levels(bars, reference)?.try_iter()? {
        let (i, col, count, reaction): (usize, usize, usize, Obj<'py>) = hit?.extract()?;
        let (id, label) = if col == 3 {
            ("support", "附近支撑")
        } else {
            ("resistance", "附近压力")
        };
        let price = bars.get_item(i)?.get_item(col)?;
        let distance = reference.sub(price)?.abs()?.div(reference)?;
        let evidence = format!(
            "参考价 {}，相距 {}。附近有 {count} 次独立测试，该次测试后两根内收盘反应幅度为 {}。",
            fmt(reference, "g")?,
            fmt(&distance, ".2%")?,
            fmt(&reaction, "g")?
        );
        out.append(group(
            id,
            label,
            &evidence,
            vec![horizontal(bars, i, col)?],
            py,
        )?)?;
    }
    Ok(out)
}

#[pyfunction]
pub fn range_candidates<'py>(bars: &Obj<'py>) -> PyResult<List<'py>> {
    let py = bars.py();
    let pairs = analysis_price_ranges(bars)?;
    let out = PyList::empty(py);
    if let Some((top, bottom, upper, lower, fraction)) =
        pairs
            .get_item(0)?
            .extract::<Option<(usize, usize, usize, usize, Obj<'py>)>>()?
    {
        let evidence = format!(
            "连续 12 根的振幅为 {}，上沿有 {upper} 次、下沿有 {lower} 次触及。",
            fmt(&fraction, ".1%")?
        );
        out.append(group(
            "consolidation",
            "震荡区间",
            &evidence,
            vec![horizontal(bars, top, 2)?, horizontal(bars, bottom, 3)?],
            py,
        )?)?;
    }
    if let Some((bottom, top, share)) = pairs
        .get_item(1)?
        .extract::<Option<(usize, usize, Obj<'py>)>>()?
    {
        let evidence = format!(
            "按 K 线典型价分为 8 档，此档占成交量 {}。边界取档内实际收盘价，属于非逐笔估算。",
            fmt(&share, ".0%")?
        );
        out.append(group(
            "volume-band",
            "成交密集带（估算）",
            &evidence,
            vec![horizontal(bars, bottom, 4)?, horizontal(bars, top, 4)?],
            py,
        )?)?;
    }
    Ok(out)
}

#[pyfunction]
#[pyo3(signature=(bars,six=false))]
pub fn stroke_candidates<'py>(bars: &Obj<'py>,six:bool) -> PyResult<List<'py>> {
    let py = bars.py();
    let (count, points) = if six {crate::analysis_strokes::stroke_points_for(bars,true)?} else {analysis_stroke_points(bars)?};
    let out = PyList::empty(py);
    if points.len() >= 2 {
        let mut lines = Vec::new();
        for i in 1..points.len() {
            lines.push(geometry(
                "trend",
                &PyList::new(py, [points.get_item(i - 1)?, points.get_item(i)?])?,
            )?);
        }
        let evidence=format!("{} 根已收盘 K 线经包含处理后为 {count} 根。相邻顶、底分型之间至少留一根独立 K 线。末笔端点可随新分型延伸。",bars.len()?);
        let evidence=if six {format!("{count} 根合并 K 线。两分型不共用 K 线，最少覆盖六根。")} else {evidence};
        out.append(group("swing-strokes", "缠论参考笔", &evidence, lines, py)?)?;
    }
    Ok(out)
}
fn pivots<'py>(bars: &Obj<'py>) -> PyResult<Obj<'py>> {
    analysis_pivots(bars)?.into_bound_py_any(bars.py())
}
#[pyfunction]
pub fn retracement<'py>(bars: &Obj<'py>, turns: &Obj<'py>) -> PyResult<Option<Dict<'py>>> {
    analysis_retracement(bars, analysis_swing_points(bars, turns)?.as_any())
}
#[pyfunction]
pub fn fibonacci_for_frame<'py>(frame: &Obj<'py>) -> PyResult<Option<Dict<'py>>> {
    let bars = analysis_confirmed_bars(frame)?;
    retracement(&bars, &pivots(&bars)?)
}

fn grids<'py>(bars: &Obj<'py>, extensions: &str) -> PyResult<List<'py>> {
    let py = bars.py();
    let out = PyList::empty(py);
    let Some(fib) = retracement(bars, &pivots(bars)?)? else {
        return Ok(out);
    };
    let get = |key| fib.as_any().get_item(key);
    let points = get("points")?.downcast_into::<PyList>()?;
    let base = group(
        "fibonacci",
        "斐波那契回撤",
        "取最近一段已确认的交替高低点，按波段终点向起点计算回撤。",
        vec![],
        py,
    )?;
    base.set_item("fibonacci", &fib)?;
    base.set_item("lines", vec![geometry("fib", &points)?])?;
    out.append(base)?;
    let levels = get("extensions")?;
    let breakout = get("extend_by_default")?.is_truthy()?;
    if levels.is_truthy()? && (extensions == "always" || extensions == "auto" && breakout) {
        let reversed = PyList::new(py, [points.get_item(1)?, points.get_item(0)?])?;
        let line = geometry("fib", &reversed)?;
        line.set_item("id", line.as_any().get_item("id")?.add("-ext")?)?;
        let ratios = PyList::empty(py);
        for item in levels.try_iter()? {
            ratios.append(item?.get_item("ratio")?)?;
        }
        line.set_item("levels", ratios)?;
        let extra = fib.copy()?;
        extra.set_item("levels", levels)?;
        let evidence = if breakout {
            "最近已收盘 K 线突破波段终点，按原方向投射。"
        } else {
            "手动包含，按原波段幅度沿趋势投射。"
        };
        let projection = group("fib-extension", "顺势扩展", evidence, vec![], py)?;
        projection.set_item("fibonacci", extra)?;
        projection.set_item("lines", vec![line])?;
        out.append(projection)?;
    }
    Ok(out)
}

#[path = "analysis_motifs.rs"]
mod motifs;
#[path = "analysis_ai_trend.rs"]
mod ai_trend;

#[pyfunction]
pub fn analysis_patterns_for_chart<'py>(
    bars: &Obj<'py>,
    patterns: &Obj<'py>,
) -> PyResult<List<'py>> {
    let py = bars.py();
    let result = PyList::empty(py);
    let point = |pair: Obj<'py>| {
        anchor(
            bars.get_item(pair.get_item(0)?)?.get_item(0)?,
            pair.get_item(1)?,
        )
    };
    for shape in patterns.call1((bars, pivots(bars)?))?.try_iter()? {
        let shape = shape?;
        let lines = PyList::empty(py);
        for edge in shape.get_item("paths")?.try_iter()? {
            let edge = edge?;
            let points = PyList::new(py, [point(edge.get_item(0)?)?, point(edge.get_item(1)?)?])?;
            lines.append(geometry("trend", &points)?)?;
        }
        let label = shape.get_item("label")?;
        let status = shape.get_item("status")?;
        let proposal = PyDict::new(py);
        proposal.set_item("id", &label)?;
        motifs::classify(&shape, &proposal)?;
        proposal.set_item("label", label)?;
        proposal.set_item("status", &status)?;
        proposal.set_item(
            "evidence",
            status.add(" · ")?.add(shape.get_item("evidence")?)?,
        )?;
        proposal.set_item("lines", lines)?;
        result.append(proposal)?;
    }
    motifs::extend(bars, &result)?;
    Ok(result)
}

// Validate the entire reply before selecting in the original candidate order.
fn selection<'py>(answer: &Obj<'py>, items: &List<'py>) -> PyResult<List<'py>> {
    let py = items.py();
    let invalid = || http_error(py, 502, Some("AI 未返回有效的候选编号，请重新生成"));
    let text = answer.extract::<String>().map_err(|_| invalid())?;
    let mut body = text.trim();
    if body.starts_with("```") && body.ends_with("```") {
        body = body
            .split_once('\n')
            .and_then(|(_, s)| s.strip_suffix("```"))
            .ok_or_else(invalid)?
            .trim();
    }
    let parsed = py
        .import("json")?
        .call_method1("loads", (body,))
        .map_err(|_| invalid())?;
    let ids = parsed
        .get_item("ids")
        .map_err(|_| invalid())?
        .downcast_into::<PyList>()
        .map_err(|_| invalid())?;
    if ids.len() > 4 {
        return Err(invalid());
    }
    let available = PyList::empty(py);
    for item in items.iter() {
        available.append(item.get_item("id")?)?;
    }
    for id in ids.iter() {
        if !id.is_exact_instance_of::<PyString>() || !available.contains(&id)? {
            return Err(invalid());
        }
    }
    let out = PyList::empty(py);
    for item in items.iter() {
        if ids.contains(item.get_item("id")?)? {
            out.append(item)?;
        }
    }
    Ok(out)
}

#[pyfunction]
pub fn analysis_drawing_proposals<'py>(
    app: &Obj<'py>,
    context: &Obj<'py>,
    focus: &str,
    ask: &Obj<'py>,
    extensions: &str,
) -> PyResult<Dict<'py>> {
    let py = context.py();
    let frame = context.get_item("frames")?.get_item(0)?;
    let bars = analysis_confirmed_bars(&frame)?;
    if focus == "strokes" {
        return analysis_stroke_preview(
            &bars,
            &frame.get_item("stale")?,
            &app.getattr("stroke_candidates")?,
        );
    }
    let payload = PyDict::new(py);
    payload.update(context.downcast::<PyDict>()?.as_mapping())?;
    let items = match focus {
        "levels" => {
            let mut price = 0.into_bound_py_any(py)?;
            let rows = if ask.is_none() { bars.clone().into_any() } else { frame.get_item("bars")? };
            for i in (0..rows.len()?).rev() {
                let close = rows.get_item(i)?.get_item(4)?;
                if close.gt(0)? {
                    price = close;
                    break;
                }
            }
            payload.set_item("reference_price", &price)?;
            level_candidates(&bars, &price)?
        }
        "ai_trend" => ai_trend::select(context, &bars, ask)?,
        "patterns" => analysis_patterns_for_chart(&bars, &app.getattr("chart_patterns")?)?,
        "fibonacci" => grids(&bars, extensions)?,
        _ => range_candidates(&bars)?,
    };
    let selected = if ask.is_none() || items.is_empty() || matches!(focus, "fibonacci" | "patterns" | "ai_trend") {
        items.clone()
    } else {
        payload.set_item("focus", app.getattr("FOCUS")?.get_item(focus)?)?;
        payload.set_item("candidates", &items)?;
        let answer = ask.call1((app.getattr("DRAW_PROMPT")?, payload))?;
        selection(&answer, &items)?
    };
    let out = PyDict::new(py);
    out.set_item("proposals", selected)?;
    let trace = PyList::empty(py);
    let candles = PyList::empty(py);
    let slice = PySlice::new(py, 0, 5, 1);
    for row in bars.iter() {
        if matches!(focus, "patterns" | "ai_trend") {
            candles.append(row.get_item(&slice)?)?;
        }
        trace.append(PyList::new(py, [row.get_item(0)?, row.get_item(4)?])?)?;
    }
    if matches!(focus, "patterns" | "ai_trend") {
        out.set_item("candles", candles)?;
    }
    out.set_item("trace", trace)?;
    out.set_item("stale", frame.get_item("stale")?)?;
    out.set_item("evaluated", items.len())?;
    Ok(out)
}
