//! Market-analysis orchestration shares the existing candle/Chan engines.
//! Host callbacks own I/O, authenticated AI calls and legacy Python datetime
//! and sorted JSON representations (review identifiers are byte-sensitive).
use crate::{
    analysis_drawings::{analysis_geometry, stroke_candidates},
    analysis_sample::{analysis_periods, analysis_sample},
    analysis_windows::{adaptive_strokes_with, analysis_valid_bars},
    chan_report::chan_retest_checks,
    chan_service::{chan_context, chan_policy, chan_tail_closed},
    market_v2::sample_issues,
    settings::http_error,
};
use nas_market_trading::sha256_hex;
use pyo3::{
    exceptions::{PyAttributeError, PyIndexError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyList, PySet, PySlice, PyString, PyTuple},
};
type Obj<'py> = Bound<'py, PyAny>;
type Dict<'py> = Bound<'py, PyDict>;
type List<'py> = Bound<'py, PyList>;

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {($($fn:ident),*) => {$(module.add_function(wrap_pyfunction!($fn,module)?)?;)*}}
    add!(
        analysis_comparisons,
        analysis_references,
        analysis_view_sample,
        analysis_data_check,
        analysis_closed_tail,
        analysis_lower_context,
        analysis_structure,
        analysis_analyze,
        analysis_context_sample
    );
    Ok(())
}

fn get<'py>(obj: &Obj<'py>, key: &str) -> PyResult<Obj<'py>> {
    if let Ok(dict) = obj.downcast_exact::<PyDict>() {
        Ok(dict
            .get_item(key)?
            .unwrap_or_else(|| obj.py().None().into_bound(obj.py())))
    } else {
        obj.call_method1("get", (key,))
    }
}
fn get_default<'py>(obj: &Obj<'py>, key: &str, default: &Obj<'py>) -> PyResult<Obj<'py>> {
    if let Ok(dict) = obj.downcast_exact::<PyDict>() {
        Ok(dict.get_item(key)?.unwrap_or_else(|| default.clone()))
    } else {
        obj.call_method1("get", (key, default))
    }
}
fn attr<'py>(obj: &Obj<'py>, key: &str, default: Obj<'py>) -> PyResult<Obj<'py>> {
    match obj.getattr(key) {
        Ok(v) => Ok(v),
        Err(e) if e.is_instance_of::<PyAttributeError>(obj.py()) => Ok(default),
        Err(e) => Err(e),
    }
}
fn boolean_attr(obj: &Obj<'_>, key: &str, default: bool) -> PyResult<bool> {
    attr(
        obj,
        key,
        default.into_pyobject(obj.py())?.to_owned().into_any(),
    )?
    .is_truthy()
}
fn us(chart: &Obj<'_>) -> PyResult<bool> {
    chart
        .getattr("symbol")?
        .call_method1("startswith", ("US.",))?
        .is_truthy()
}
fn zone(us: bool) -> &'static str {
    if us {
        "America/New_York"
    } else {
        "Asia/Shanghai"
    }
}
fn list_or_empty<'py>(value: Obj<'py>) -> PyResult<Obj<'py>> {
    if value.is_truthy()? {
        Ok(value)
    } else {
        Ok(PyList::empty(value.py()).into_any())
    }
}
fn loads<'py>(host: &Obj<'py>, s: &str) -> PyResult<Obj<'py>> {
    host.getattr("json")?.call_method1("loads", (s,))
}
fn dumps(host: &Obj<'_>, value: &Obj<'_>, sorted: bool) -> PyResult<String> {
    let json = host.getattr("json")?;
    if sorted {
        let kw = PyDict::new(host.py());
        kw.set_item("sort_keys", true)?;
        json.call_method("dumps", (value,), Some(&kw))?.extract()
    } else {
        json.call_method1("dumps", (value,))?.extract()
    }
}
fn slice<'py>(rows: &Obj<'py>, start: isize, end: isize) -> PyResult<Obj<'py>> {
    rows.get_item(PySlice::new(rows.py(), start, end, 1))
}
fn compatible(primary: &Obj<'_>, lower: &Obj<'_>) -> PyResult<bool> {
    for key in ["mode", "provider", "adjustment"] {
        if !get(primary, key)?.eq(get(lower, key)?)? {
            return Ok(false);
        }
    }
    Ok(true)
}
fn status<'py>(period: &Obj<'py>, label: &str) -> PyResult<Dict<'py>> {
    let out = PyDict::new(period.py());
    out.set_item("period", period)?;
    out.set_item("status", label)?;
    Ok(out)
}

#[pyfunction]
fn analysis_comparisons<'py>(host: &Obj<'py>, chart: &Obj<'py>) -> PyResult<List<'py>> {
    let py = host.py();
    let us = us(chart)?;
    let period = chart.getattr("period")?;
    let primary = if period.eq("240m")? && !us {
        PyString::new(py, "1d").into_any()
    } else {
        period
    };
    let result = PyList::empty(py);
    for p in host.getattr("PERIODS")?.try_iter()? {
        let p = p?;
        if !p.eq(&primary)? && (!p.eq("240m")? || us) {
            result.append(p)?;
        }
    }
    Ok(result)
}
#[pyfunction]
fn analysis_references<'py>(host: &Obj<'py>, chart: &Obj<'py>) -> PyResult<(List<'py>, List<'py>)> {
    let (higher, defaults) = analysis_periods(chart, &host.getattr("PERIODS")?)?;
    if !attr(chart, "methods", host.py().None().into_bound(host.py()))?.is_none() {
        return Ok((analysis_comparisons(host, chart)?, defaults));
    }
    Ok((higher, defaults))
}
#[pyfunction]
fn analysis_view_sample<'py>(
    host: &Obj<'py>,
    chart: &Obj<'py>,
    period: &Obj<'py>,
    limit: &Obj<'py>,
    before: &Obj<'py>,
) -> PyResult<Dict<'py>> {
    let expanded = boolean_attr(chart, "expanded", false)? && before.is_none();
    let count = if expanded {
        (if period.eq(chart.getattr("period")?)? {
            240_i32
        } else {
            80_i32
        })
        .into_pyobject(host.py())?
        .into_any()
    } else {
        limit.clone()
    };
    let frame = analysis_sample(host, chart, period, &count, before)?;
    if expanded {
        frame.set_item("expanded", true)?;
    }
    Ok(frame)
}

#[pyfunction]
fn analysis_data_check<'py>(host: &Obj<'py>, body: &Obj<'py>) -> PyResult<Dict<'py>> {
    let py = host.py();
    let higher = host
        .call_method1("reference_periods", (body,))?
        .get_item(0)?;
    let refs = list_or_empty(body.getattr("references")?)?;
    let primary = body.getattr("period")?;
    let us = us(body)?;
    let tz = host.getattr("ZoneInfo")?.call1((zone(us),))?;
    let datetime = host.getattr("datetime")?;
    let replace = PyDict::new(py);
    replace.set_item("tzinfo", host.getattr("timezone")?.getattr("utc")?)?;
    let issues = PyList::empty(py);
    let counts = PyDict::new(py);
    let periods = PyList::new(py, [primary.clone()])?;
    periods.call_method1("extend", (&refs,))?;
    for p in periods.iter() {
        let is_primary = p.eq(&primary)?;
        if !is_primary && !higher.contains(&p)? {
            return Err(http_error(py, 422, Some("参考周期需高于主周期")));
        }
        let minimum = if is_primary { 80 } else { 40 };
        let frame = host.call_method1("sample", (body, &p, minimum))?;
        let rows = analysis_valid_bars(&get_default(&frame, "bars", PyList::empty(py).as_any())?)?;
        let mut wall = Vec::with_capacity(rows.len());
        // DateTime's exact historical zone and int timestamp behavior remain
        // identical to the public Python adapter (including fractional labels
        // and DST fold). The gap/session decision itself is shared Rust logic.
        for r in rows.iter() {
            let stamp = datetime
                .call_method1("fromtimestamp", (r.get_item(0)?, &tz))?
                .call_method("replace", (), Some(&replace))?
                .call_method0("timestamp")?;
            wall.push(
                py.import("builtins")?
                    .getattr("int")?
                    .call1((stamp,))?
                    .extract::<i64>()?,
            );
        }
        counts.set_item(&p, rows.len())?;
        let period: String = p.extract()?;
        let mut reasons = sample_issues(
            wall,
            &period,
            us,
            get(&frame, "stale")?.is_truthy()?,
            minimum,
        );
        if get(&frame, "issue")?.is_truthy()? {
            reasons.push(frame.get_item("issue")?.str()?.extract()?);
        }
        for reason in reasons {
            issues.append(format!("{period} · {reason}"))?;
        }
    }
    let mut suggested = py.None().into_bound(py);
    if refs.len()? < 3 {
        let (higher, _) = analysis_periods(body, &host.getattr("PERIODS")?)?;
        for p in higher.iter() {
            if !refs.contains(&p)? {
                suggested = p;
                break;
            }
        }
    }
    if !refs.is_truthy()?
        && suggested.is_truthy()?
        && !body.getattr("expanded")?.is_truthy()?
        && !body.getattr("structure_key")?.is_truthy()?
    {
        issues.append("尚无更高周期用于交叉核对")?;
    }
    let out = PyDict::new(py);
    out.set_item("issues", issues)?;
    out.set_item("counts", counts)?;
    out.set_item("higher", suggested)?;
    Ok(out)
}

#[pyfunction(signature=(host,chart,period,rows,frame=None))]
fn analysis_closed_tail(
    host: &Obj<'_>,
    chart: &Obj<'_>,
    period: &str,
    rows: &Obj<'_>,
    frame: Option<&Obj<'_>>,
) -> PyResult<bool> {
    if !rows.is_truthy()? || !rows.get_item(-1)?.is_truthy()? {
        return Ok(false);
    }
    let meta = match frame {
        Some(f) if f.is_truthy()? => f.clone(),
        _ => PyDict::new(host.py()).into_any(),
    };
    let mode = get_default(&meta, "mode", &chart.getattr("mode")?)?;
    let stamp = rows.get_item(-1)?.get_item(0)?.extract::<i64>()?;
    let now = host
        .getattr("datetime")?
        .call_method1("now", (host.getattr("timezone")?.getattr("utc")?,))?
        .call_method0("timestamp")?;
    let now = host
        .py()
        .import("builtins")?
        .getattr("int")?
        .call1((now,))?
        .extract::<i64>()?;
    let label: Option<String> = get(&meta, "tail_label")?.extract()?;
    Ok(chan_tail_closed(
        stamp,
        now,
        period,
        us(chart)?,
        mode.eq("regular")?,
        get(&meta, "tail_confirmed")?.extract()?,
        label.as_deref(),
        mode.eq("all")?,
    ))
}

#[pyfunction]
fn analysis_lower_context<'py>(
    host: &Obj<'py>,
    chart: &Obj<'py>,
    source: &Obj<'py>,
    structure: &Obj<'py>,
) -> PyResult<List<'py>> {
    let py = host.py();
    let analysis = structure.get_item("analysis")?;
    let refs = analysis.get_item("suggested_periods")?;
    let pens = analysis.get_item("pens")?;
    let out = PyList::empty(py);
    if !pens.is_truthy()? || structure.get_item("stale")?.is_truthy()? {
        for p in refs.try_iter()? {
            out.append(status(&p?, "insufficient")?)?;
        }
        return Ok(out);
    }
    let pen = pens.get_item(-1)?;
    for p in refs.try_iter()? {
        let p = p?;
        let lower = host.call_method1("sample", (chart, &p, 640))?;
        if get(&lower, "issue")?.is_truthy()?
            || get(&lower, "stale")?.is_truthy()?
            || !get(&lower, "bars")?.is_truthy()?
        {
            out.append(status(&p, "unavailable")?)?;
            continue;
        }
        if !get(&lower, "period")?.eq(&p)? || !compatible(source, &lower)? {
            out.append(status(&p, "incompatible")?)?;
            continue;
        }
        let data = lower.get_item("bars")?;
        let closed = if host
            .call_method1("closed_tail", (chart, &p, &data, &lower))?
            .is_truthy()?
        {
            data
        } else {
            slice(&data, 0, -1)?
        };
        let result = (|| -> PyResult<_> {
            let result = chan_context(
                py,
                &closed,
                &p.extract::<String>()?,
                us(chart)?,
                structure.get_item("as_of")?.extract()?,
                pen.get_item("from")?.extract()?,
                pen.get_item("to")?.extract()?,
            )?;
            loads(host, &result)
        })();
        match result {
            Ok(v) => out.append(v)?,
            Err(e)
                if e.is_instance_of::<PyValueError>(py)
                    || e.is_instance_of::<PyTypeError>(py)
                    || e.is_instance_of::<PyIndexError>(py) =>
            {
                out.append(status(&p, "unavailable")?)?
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

fn structure_evidence<'py>(
    host: &Obj<'py>,
    bars: &Obj<'py>,
    anchors: &Obj<'py>,
    frame: &Obj<'py>,
    zone: &str,
    count: usize,
    visual: bool,
    audit: bool,
) -> PyResult<Dict<'py>> {
    let kw = PyDict::new(host.py());
    kw.set_item("visual", visual)?;
    kw.set_item("audit", audit)?;
    host.call_method(
        "structure_evidence",
        (bars, anchors, frame, zone, count),
        Some(&kw),
    )?
    .downcast_into::<PyDict>()
    .map_err(Into::into)
}
fn point<'py>(time: &Obj<'py>, price: &Obj<'py>) -> PyResult<Dict<'py>> {
    let d = PyDict::new(time.py());
    d.set_item("time", time)?;
    d.set_item("price", price)?;
    Ok(d)
}

/// An explicit closed tail is included by appending the sentinel consumed by
/// `analysis_confirmed_bars`. Keep the report and drawing paths identical.
fn seal_frame<'py>(
    host: &Obj<'py>,
    chart: &Obj<'py>,
    period: &Obj<'py>,
    frame: &Obj<'py>,
    rows: &Obj<'py>,
) -> PyResult<()> {
    let py = host.py();
    if host
        .call_method1("closed_tail", (chart, period, rows, frame))?
        .is_truthy()?
    {
        let n = if get(frame, "expanded")?.is_truthy()? {
            239
        } else {
            79
        };
        let keep = PyList::new(
            py,
            slice(rows, -n, isize::MAX)?
                .try_iter()?
                .collect::<PyResult<Vec<_>>>()?,
        )?;
        keep.append(py.None())?;
        frame.set_item("bars", keep)?;
    }
    Ok(())
}

#[pyfunction]
fn analysis_context_sample<'py>(
    context: &Obj<'py>,
    helpers: &Obj<'py>,
    body: &Obj<'py>,
    period: &Obj<'py>,
    limit: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = context.py();
    let host = context.getattr("host")?;
    let frame = host.call_method1("sample", (body, period, limit))?;
    let primary = period.eq(body.getattr("period")?)?;
    let methods = attr(body, "methods", py.None().into_bound(py))?;
    if !methods.is_none() {
        seal_frame(&host, body, period, &frame, &frame.get_item("bars")?)?;
        if primary
            && !host
                .call_method1("confirmed_bars", (&frame,))?
                .is_truthy()?
        {
            return Err(http_error(py, 503, Some("主周期暂无已收盘 K 线")));
        }
        if !methods.contains("strokes")? {
            return Ok(frame);
        }
    }
    if primary && host.hasattr("stroke_analysis")? && get(&frame, "bars")?.is_truthy()? {
        let snap = host.call_method1("stroke_analysis", (body, &frame))?;
        context.setattr("snapshot", &snap)?;
        let evidence = snap.get_item("structure")?;
        context.setattr("primary", &evidence)?;
        frame.set_item("structure", evidence)?;
        return Ok(frame);
    }
    let bars = host.call_method1("confirmed_bars", (&frame,))?;
    let six = attr(body, "six", false.into_pyobject(py)?.to_owned().into_any())?;
    let anchors = helpers.call_method1("report_anchors", (&bars, six))?;
    let evidence = helpers.call_method1(
        "structure_evidence",
        (&bars, anchors, &frame, zone(us(body)?)),
    )?;
    frame.set_item("structure", &evidence)?;
    if primary {
        context.setattr("primary", evidence)?;
    }
    Ok(frame)
}

#[pyfunction(signature=(host,chart,frame=None,*,visual=false,audit=false,context=false))]
fn analysis_structure<'py>(
    host: &Obj<'py>,
    chart: &Obj<'py>,
    frame: Option<&Obj<'py>>,
    visual: bool,
    audit: bool,
    context: bool,
) -> PyResult<Dict<'py>> {
    let py = host.py();
    let period = chart.getattr("period")?;
    let frame = match frame {
        Some(f) => py.get_type::<PyDict>().call1((f,))?,
        None => host.call_method1("sample", (chart, &period, 80))?,
    }
    .downcast_into::<PyDict>()?;
    frame.set_item("chan_full", true)?;
    let six = attr(chart, "six", false.into_pyobject(py)?.to_owned().into_any())?;
    frame.set_item("six", &six)?;
    let six = six.is_truthy()?;
    let policy = attr(
        chart,
        "chan_policy",
        PyString::new(py, "balanced").into_any(),
    )?;
    let rows = list_or_empty(get(frame.as_any(), "bars")?)?;
    seal_frame(host, chart, &period, frame.as_any(), &rows)?;
    if !host
        .call_method1("confirmed_bars", (&frame,))?
        .is_truthy()?
    {
        return Err(http_error(
            py,
            503,
            Some("当前周期暂无可用的已收盘 K 线，请稍后重试。"),
        ));
    }
    let (result, bars) = adaptive_strokes_with(
        frame.as_any(),
        |before, limit| host.call_method1("sample", (chart, &period, limit, before)),
        |window| stroke_candidates(window, six).map(|v| v.into_any()),
    )?;
    if bars.is_empty() {
        return Err(http_error(
            py,
            503,
            Some("缺少已收盘的有效 K 线，无法计算参考笔。"),
        ));
    }
    let proposals = result.as_any().get_item("proposals")?;
    let lines = if proposals.is_truthy()? {
        proposals.get_item(0)?.get_item("lines")?
    } else {
        PyList::empty(py).into_any()
    };
    let ends = PyList::empty(py);
    let mut anchors = PyList::empty(py).into_any();
    if lines.is_truthy()? {
        ends.append(lines.get_item(0)?.get_item("points")?.get_item(0)?)?;
        for l in lines.try_iter()? {
            ends.append(l?.get_item("points")?.get_item(1)?)?;
        }
        anchors = host.call_method1("report_anchors", (&bars, six))?;
        let suffix = slice(&anchors, -(ends.len() as isize), isize::MAX)?;
        let mut valid = suffix.len()? == ends.len();
        if valid {
            for (a, p) in suffix.try_iter()?.zip(ends.iter()) {
                let (i, column): (Obj<'_>, Obj<'_>) = a?.extract()?;
                let row = bars.as_any().get_item(i)?;
                if !row.get_item(0)?.eq(p.get_item("time")?)?
                    || !row.get_item(column)?.eq(p.get_item("price")?)?
                {
                    valid = false;
                    break;
                }
            }
        }
        if !valid {
            return Err(http_error(
                py,
                409,
                Some("完整历史与画线端点不一致，暂停标注，请刷新行情。"),
            ));
        }
    }
    frame.set_item("stale", result.as_any().get_item("stale")?)?;
    let us = us(chart)?;
    let zone = zone(us);
    let evidence = structure_evidence(
        host,
        bars.as_any(),
        &anchors,
        frame.as_any(),
        zone,
        ends.len(),
        visual,
        audit,
    )?;
    let crosscheck = evidence.call_method1("pop", ("audit", py.None()))?;
    evidence.set_item("six", six)?;
    evidence.set_item("chan_policy", &policy)?;
    let mut checks = "[]".to_owned();
    if !policy.eq("strict")?
        && period.eq("5m")?
        && get(evidence.as_any(), "retests")?.is_truthy()?
        && !get(evidence.as_any(), "stale")?.is_truthy()?
    {
        let minute = host.call_method1("sample", (chart, "1m", 1000))?;
        if get(&minute, "period")?.eq("1m")?
            && !get(&minute, "issue")?.is_truthy()?
            && !get(&minute, "stale")?.is_truthy()?
            && compatible(frame.as_any(), &minute)?
        {
            // chan_retest_checks itself truncates at the last known upper bar.
            checks = chan_retest_checks(py, bars.as_any(), &minute.get_item("bars")?, us, six)?;
        }
    }
    if checks != "[]" || policy.eq("early")? {
        let fields = PyDict::new(py);
        for k in ["retests", "strokes", "observations", "candidates", "stale"] {
            fields.set_item(k, evidence.as_any().get_item(k)?)?;
        }
        let merged = chan_policy(
            &dumps(host, fields.as_any(), false)?,
            &checks,
            &policy.extract::<String>()?,
        )?;
        evidence.call_method1("update", (loads(host, &merged)?,))?;
    }
    // Keep the old sorted Python JSON exactly (including integer/float and
    // escaped Unicode spelling). Optional inclusion/context never affects key.
    let key_fields = PyDict::new(py);
    for (k, v) in evidence.iter() {
        if !k.eq("inclusion")? {
            key_fields.set_item(k, v)?;
        }
    }
    let snapshot = PyList::new(
        py,
        [
            chart.getattr("symbol")?,
            chart.getattr("mode")?,
            chart.getattr("adjustment")?,
            key_fields.into_any(),
            bars.clone().into_any(),
        ],
    )?;
    let key = sha256_hex(dumps(host, snapshot.as_any(), true)?.as_bytes());
    evidence.set_item("key", &key)?;
    let requested = attr(chart, "structure_key", py.None().into_bound(py))?;
    if requested.is_truthy()? && !requested.eq(&key)? {
        return Err(http_error(
            py,
            409,
            Some("行情已变化，请重新计算参考笔后再解读。"),
        ));
    }
    result.set_item(
        "histogram",
        evidence.call_method1("pop", ("histogram", PyList::empty(py)))?,
    )?;
    if context {
        evidence.as_any().get_item("analysis")?.set_item(
            "multi_timeframe",
            host.call_method1("lower_context", (chart, &frame, &evidence))?,
        )?;
    }
    result.set_item("structure", &evidence)?;
    if audit {
        result.set_item("audit", crosscheck)?;
        let src = PyDict::new(py);
        src.set_item("symbol", chart.getattr("symbol")?)?;
        src.set_item("period", &period)?;
        src.set_item("mode", frame.as_any().get_item("mode")?)?;
        for k in ["provider", "adjustment", "series_revision"] {
            src.set_item(k, get(frame.as_any(), k)?)?;
        }
        src.set_item("count", bars.len())?;
        src.set_item("first_bar", bars.as_any().get_item(0)?.get_item(0)?)?;
        src.set_item("last_bar", bars.as_any().get_item(-1)?.get_item(0)?)?;
        result.set_item("source", src)?;
    }
    let platforms = evidence.as_any().get_item("platforms")?;
    if platforms.is_truthy()? {
        let z = platforms.get_item(-1)?;
        let start = evidence
            .as_any()
            .get_item("strokes")?
            .get_item(z.get_item("start")?)?
            .get_item(0)?;
        for (id, label, (lo, hi)) in [
            ("chan-center", "参考中枢上下沿", ("low", "high")),
            ("chan-range", "平台震荡区间", ("range_low", "range_high")),
        ] {
            let line_start = if id == "chan-center" {
                get_default(&z, "band_start", &start)?
            } else {
                start.clone()
            };
            let values = [z.get_item(lo)?, z.get_item(hi)?];
            if id == "chan-range"
                && values[0].eq(z.get_item("low")?)?
                && values[1].eq(z.get_item("high")?)?
            {
                continue;
            }
            let low: String = values[0].call_method1("__format__", ("g",))?.extract()?;
            let high: String = values[1].call_method1("__format__", ("g",))?.extract()?;
            let lines = PyList::empty(py);
            for val in values {
                let pt = point(&line_start, &val)?;
                lines.append(analysis_geometry("horizontal", &PyTuple::new(py, [pt])?)?)?;
            }
            let group = PyDict::new(py);
            group.set_item("id", id)?;
            group.set_item("label", label)?;
            group.set_item("evidence", format!("最近平台 · {low} – {high}"))?;
            group.set_item("lines", lines)?;
            proposals.call_method1("append", (group,))?;
        }
    }
    Ok(result)
}

#[pyfunction]
fn analysis_analyze<'py>(
    host: &Obj<'py>,
    body: &Obj<'py>,
    config: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = host.py();
    let methods = body.getattr("methods")?;
    let key = body.getattr("structure_key")?;
    let focus = body.getattr("drawing_focus")?;
    let watch = body.getattr("watch_instruction")?;
    if !methods.is_none()
        && (key.is_truthy()?
            || focus.is_truthy()?
            || watch.is_truthy()?
            || PySet::new(py, methods.try_iter()?.collect::<PyResult<Vec<_>>>()?)?.len()
                != methods.len()?)
    {
        return Err(http_error(py, 422, Some("综合分析方法重复或请求冲突")));
    }
    if body.getattr("preflight")?.is_truthy()? {
        return host.call_method1("data_check", (body,));
    }
    if focus.eq("strokes")? {
        let result = host.call_method1("stroke_analysis", (body,))?;
        let references = PyList::empty(py);
        result.set_item("references", &references)?;
        for p in list_or_empty(body.getattr("references")?)?.try_iter()? {
            let p = p?;
            if !host
                .call_method1("reference_periods", (body,))?
                .get_item(0)?
                .contains(&p)?
            {
                return Err(http_error(py, 422, Some("请选择更高的参考周期")));
            }
            let frame = host.call_method1("sample", (body, &p, 40))?;
            let bars = host.call_method1("confirmed_bars", (&frame,))?;
            let anchors = host.call_method1("report_anchors", (&bars, body.getattr("six")?))?;
            references.append(host.call_method1(
                "structure_evidence",
                (&bars, anchors, &frame, zone(us(body)?)),
            )?)?;
        }
        return Ok(result);
    }
    if focus.is_truthy()? || watch.is_truthy()? {
        return host.call_method1("analysis_report", (host, body, config));
    }
    let context = host.getattr("ReportContext")?.call1((host,))?;
    let review = body.getattr("chan_review")?.is_truthy()?
        && list_or_empty(methods.clone())?.contains("strokes")?;
    if review {
        context.setattr("complete", context.getattr("review_completion")?)?;
    }
    if key.is_truthy()? {
        context.setattr("PROMPT", host.getattr("STRUCTURE_REVIEW_PROMPT")?)?;
    }
    let report = host.call_method1("analysis_report", (&context, body, config))?;
    if review {
        report.set_item("chan_review", true)?;
        let review = context.getattr("review")?;
        if review.is_truthy()? && !get(&report, "supplement")?.is_truthy()? {
            report.set_item("review", review)?;
        }
    }
    let primary = context.getattr("primary")?;
    if !primary.is_none() && methods.is_none() {
        report.set_item("structure", primary)?;
    }
    Ok(report)
}
