//! Model picks closed bars. Prices always come from the request snapshot.
use super::*;
use serde_json::Value;

const PROMPT: &str = r#"你是图表分析员。直接阅读按时间排列的整段已收盘K线，独立选择最能代表主要斜向压力和支撑的锚点。不要调用工具。先找主波段、起涨或起跌处和显著高低点，再看多次接触；尽量覆盖完整主趋势，避免只取末尾小波动。允许短暂影线偏离，不要求共线。持续收盘穿越后已失效的线不要选。每侧至多一条，无清晰趋势可不选。只返回JSON对象 {"lines":[{"side":"resistance","indices":[整数序号,整数序号,整数序号],"reason":"简短中文选点依据"}]}，无有效线返回 {"lines":[]}。side 只能是 resistance（取最高价）或 support（取最低价）。每条选3到7个不同且分散的真实K线序号，按时间升序。只给传入的序号，不编造价格或时间，不提供交易建议。"#;

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    (values[mid] + values[(values.len() - 1) / 2]) / 2.
}

pub(super) fn select<'py>(
    context: &Obj<'py>,
    bars: &List<'py>,
    ask: &Obj<'py>,
) -> PyResult<List<'py>> {
    let py = bars.py();
    let err = || {
        http_error(
            py,
            502,
            Some("模型未返回可核验的选点，请重新分析。没有使用规则线代替。"),
        )
    };
    let n = bars.len();
    if n < 5 {
        return Err(http_error(py, 422, Some("已收盘行情不足，无法选点。")));
    }
    let payload = PyDict::new(py);
    payload.set_item("symbol", context.get_item("symbol")?)?;
    payload.set_item("period", context.get_item("primary")?)?;
    payload.set_item("columns", vec!["index", "open", "high", "low", "close"])?;
    let input = PyList::empty(py);
    let mut r = Vec::new();
    for (i, b) in bars.iter().enumerate() {
        let row = PyList::new(py, [i])?;
        for j in 1..=4 {
            row.append(b.get_item(j)?)?;
        }
        input.append(row)?;
        let price = |j: usize| b.get_item(j)?.extract::<f64>();
        r.push([price(2)?, price(3)?, price(4)?]);
    }
    payload.set_item("bars", input)?;
    let response = ask.call1((PROMPT, payload))?.extract::<String>()?;
    let raw = response.trim();
    let text = raw
        .strip_prefix("```")
        .and_then(|s| s.split_once('\n'))
        .and_then(|(_, s)| s.strip_suffix("```"))
        .unwrap_or(raw);
    let value: Value = serde_json::from_str(text).map_err(|_| err())?;
    let lines = value["lines"]
        .as_array()
        .filter(|a| a.len() <= 2)
        .ok_or_else(err)?;
    let mut used = [false; 2];
    let out = PyList::empty(py);
    let noise = median(r.iter().map(|v| v[0] - v[1]).collect());
    for line in lines {
        let (col, label) = match line["side"].as_str() {
            Some("resistance") => (0, "AI 压力线"),
            Some("support") => (1, "AI 支撑线"),
            _ => return Err(err()),
        };
        if used[col] {
            return Err(err());
        }
        used[col] = true;
        let ids = line["indices"]
            .as_array()
            .filter(|a| (3..=7).contains(&a.len()))
            .ok_or_else(err)?
            .iter()
            .map(|v| {
                v.as_u64()
                    .filter(|i| *i < n as u64)
                    .map(|i| i as usize)
                    .ok_or_else(err)
            })
            .collect::<PyResult<Vec<_>>>()?;
        if ids.windows(2).any(|w| w[0] >= w[1]) {
            return Err(err());
        }
        let reason = line["reason"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().count() <= 200)
            .ok_or_else(err)?;
        // Theil–Sen fit over the model's anchors only, with no pivot prefilter.
        let mut slopes = Vec::new();
        for (k, &i) in ids.iter().enumerate() {
            for &j in &ids[k + 1..] {
                slopes.push((r[j][col] - r[i][col]) / (j - i) as f64);
            }
        }
        let slope = median(slopes);
        let intercept = median(ids.iter().map(|&i| r[i][col] - slope * i as f64).collect());
        let fit = |i: usize| intercept + slope * i as f64;
        let first = ids[0];
        let last = n - 1;
        let residual = ids
            .iter()
            .map(|&i| (r[i][col] - fit(i)).abs())
            .fold(0., f64::max);
        if !fit(first).is_finite() || !fit(last).is_finite() || fit(first).min(fit(last)) <= 0. {
            return Err(err());
        }
        let beyond = |i: usize| {
            if col == 0 {
                r[i][2] - fit(i)
            } else {
                fit(i) - r[i][2]
            }
        };
        let crossed = (last - 1..=last).all(|i| beyond(i) > noise);
        let status = if crossed {
            "最近两根收盘明显越线"
        } else if residual > 2. * noise {
            "选点分散，需复核"
        } else {
            "模型选点"
        };
        let points = PyList::empty(py);
        for i in [first, last] {
            points.append(anchor(
                bars.get_item(i)?.get_item(0)?,
                fit(i).into_bound_py_any(py)?,
            )?)?;
        }
        let anchors = PyList::empty(py);
        for &i in &ids {
            anchors.append(analysis_point(&bars.get_item(i)?, col + 2)?)?;
        }
        let p = PyDict::new(py);
        p.set_item("id", label)?;
        p.set_item("label", label)?;
        p.set_item("lines", PyList::new(py, [geometry("trend", &points)?])?)?;
        p.set_item("group", "AI 拟合")?;
        p.set_item("status", status)?;
        p.set_item("anchors", anchors)?;
        p.set_item("visible", !crossed && residual <= 2. * noise)?;
        p.set_item("span", n - first)?;
        p.set_item(
            "evidence",
            format!("{status} · {reason} 最大价格偏差 {residual:.4}。"),
        )?;
        out.append(p)?;
    }
    Ok(out)
}
