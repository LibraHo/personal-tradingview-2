//! V2 analysis rules shared by drawing previews, reports and historical data checks.
use pyo3::prelude::*;

#[pyfunction]
pub fn overlaps(prices: Vec<f64>) -> Vec<(usize, f64, f64, i32)> {
    let mut out = Vec::new();
    for (i, legs) in prices.windows(4).enumerate() {
        let low = legs
            .windows(2)
            .map(|p| p[0].min(p[1]))
            .fold(f64::NEG_INFINITY, f64::max);
        let high = legs
            .windows(2)
            .map(|p| p[0].max(p[1]))
            .fold(f64::INFINITY, f64::min);
        if low >= high {
            continue;
        }
        let side = match prices.get(i + 4..i + 6) {
            Some([a, b]) if a > b && *b > high => 1,
            Some([a, b]) if a < b && *b < low => -1,
            _ => 0,
        };
        out.push((i, low, high, side));
    }
    out
}

#[pyfunction]
pub fn chan_momentum(close: Vec<f64>) -> Vec<f64> {
    let mut fast = close.first().copied().unwrap_or_default();
    let mut slow = fast;
    let mut signal = 0.;
    close
        .into_iter()
        .map(|v| {
            fast += 2. / 13. * (v - fast);
            slow += 2. / 27. * (v - slow);
            signal += 0.2 * (fast - slow - signal);
            fast - slow - signal
        })
        .collect()
}

#[pyfunction]
pub fn sample_issues(
    times: Vec<i64>,
    period: &str,
    us: bool,
    stale: bool,
    minimum: usize,
) -> Vec<String> {
    let mut issues = Vec::new();
    if stale {
        issues.push("行情缓存过期".into())
    }
    if times.len() < minimum {
        issues.push(format!("只有 {} 根，期望至少 {} 根", times.len(), minimum))
    }
    if times.windows(2).any(|t| t[1] <= t[0]) {
        issues.push("时间重复或倒序".into())
    }
    if let Some(step) = period.strip_suffix('m').and_then(|v| v.parse::<i64>().ok()) {
        let mut missing = 0;
        for t in times.windows(2) {
            let (a, b) = (t[0], t[1]);
            // Only flag holes within one continuous regular session. US UTC offset
            // is supplied by the host via exchange-local wall clock timestamps.
            let minute = |s: i64| s.rem_euclid(86400) / 60;
            let (x, y) = (minute(a), minute(b));
            if a / 86400 != b / 86400 || y - x <= step {
                continue;
            }
            if (us && x >= 570 && y <= 960)
                || (!us && ((x >= 570 && y <= 690) || (x >= 780 && y <= 900)))
            {
                missing += 1
            }
        }
        if missing > 0 {
            issues.push(format!("常规交易时段有 {missing} 处疑似缺口"))
        }
    }
    issues
}

#[pyfunction]
pub fn flow_totals(values: Vec<Option<f64>>) -> (f64, usize) {
    values
        .into_iter()
        .flatten()
        .filter(|v| v.is_finite() && *v >= 0.)
        .fold((0., 0), |(s, n), v| (s + v, n + 1))
}

#[pyfunction]
pub fn volume_signal(volume: f64, base: f64, body: f64, edge: f64, change: f64) -> &'static str {
    let ratio = volume / base;
    if volume == 0. {
        "无成交"
    } else if ratio >= 1.5 && (body <= 0.35 || (0.3..=0.7).contains(&edge)) {
        "放量分歧"
    } else if ratio >= 1. && body >= 0.6 && edge >= 0.8 && change > 0. {
        "看多一致"
    } else if ratio >= 1. && body >= 0.6 && edge <= 0.2 && change < 0. {
        "看空一致"
    } else if ratio <= 0.65 {
        "缩量观望"
    } else {
        "中性"
    }
}

/// Read only the industry tab. Never include concept or geographical categories.
#[pyfunction]
pub fn flow_directory(html:&str)->Vec<String>{
    let Some((_,body))=html.split_once(r#"<div class="pop-cont">"#)else{return vec![]};
    let Some((list,_))=body.split_once("</div>")else{return vec![]};
    let mut out=std::collections::BTreeSet::new();
    for link in list.split("/bkzj/").skip(1){
        if let Some((code,_))=link.split_once(".html"){
            if code.len()==6 && code.starts_with("BK") && code[2..].bytes().all(|b|b.is_ascii_digit()){out.insert(code.to_owned());}
        }
    }
    out.into_iter().collect()
}

/// One observation per source day and sector. Keep previously cached rows on partial failures.
#[pyfunction]
pub fn flow_merge(previous:&str,incoming:&str,stamp:i64)->PyResult<String>{
    use serde_json::{json,Value};
    use std::collections::BTreeMap;
    let parse=|s:&str| serde_json::from_str::<Value>(s).map_err(|_|pyo3::exceptions::PyValueError::new_err("资金记录格式无效"));
    let mut days:BTreeMap<String,(i64,BTreeMap<String,Value>)>=BTreeMap::new();
    let old=parse(previous)?;
    let new=parse(incoming)?;
    for (records,update) in [(&old,false),(&new,true)] {
        for day in records.as_array().into_iter().flatten(){
            let Some(date)=day["day"].as_str()else{continue};
            if chrono::NaiveDate::parse_from_str(date,"%Y-%m-%d").is_err(){continue}
            for row in day["rows"].as_array().into_iter().flatten(){
                let Some(symbol)=row["symbol"].as_str()else{continue};
                if !symbol.starts_with("BK") || !row["flow"].is_number(){continue}
                let entry=days.entry(date.to_owned()).or_default();
                entry.0=if update{stamp}else{day["captured"].as_i64().unwrap_or(0)};
                entry.1.insert(symbol.to_owned(),row.clone());
            }
        }
    }
    let output:Vec<_>=days.into_iter().rev().take(20).map(|(day,(time,rows))|
       json!({"day":day,"captured":time,"source":"eastmoney","rows":rows.into_values().collect::<Vec<_>>()})
    ).collect();
    Ok(json!(output).to_string())
}

#[pyfunction]
pub fn daily_returns(descending: Vec<Option<f64>>) -> Vec<Option<f64>> {
    descending.iter().enumerate().map(|(i,v)|{
        let current=(*v)?;
        let prior=(*descending.get(i+1)?)?;
        (prior>0. && current>0. && current.is_finite() && prior.is_finite())
            .then(||(current/prior-1.)*100.)
    }).collect()
}

#[pyfunction]
pub fn relative_flow(values: Vec<Option<f64>>, amount: Option<f64>) -> (Option<f64>, Option<f64>) {
    let Some(v) = amount else { return (None, None) };
    let prev = values
        .first()
        .copied()
        .flatten()
        .filter(|n| *n > 0.)
        .map(|n| v / n - 1.);
    let total = values.iter().copied().sum::<Option<f64>>();
    (
        prev,
        total
            .filter(|n| *n > 0. && values.len() == 5)
            .map(|n| v * 5. / n),
    )
}

#[pyfunction]
pub fn chan_zones(prices: Vec<f64>) -> Vec<(usize, usize, f64, f64)> {
    let mut zones = Vec::new();
    let mut end = 0;
    for (i, lo, hi, _) in overlaps(prices.clone()) {
        if i < end {
            continue;
        }
        end = i + 3;
        while end + 1 < prices.len()
            && prices[end].min(prices[end + 1]) <= hi
            && prices[end].max(prices[end + 1]) >= lo
        {
            end += 1
        }
        zones.push((i, end, lo, hi));
    }
    zones
}

// Test the envelopes only through the pivot under review. The common
// departure endpoint belongs to the incoming leg of the second center.
pub(crate) fn trend_entry(prices: &[f64], zones: &[(usize,usize,f64,f64)],
    n: usize, k: usize, dir: f64) -> bool {
    if n == 0 { return false; }
    let (prev,end,_,_) = zones[n-1];
    let a = zones[n].0;
    if prev >= end || end > a || a > k || k >= prices.len() ||
        (prices[a]-prices[a-1])*dir <= 0. { return false; }
    let limit = prices[prev..end].iter().map(|p| p*dir).fold(f64::NEG_INFINITY, f64::max);
    prices[a..=k].iter().all(|p| p*dir > limit)
}

type Signal = (usize, String, Option<f64>, Option<f64>);
#[pyfunction]
pub fn chan_signals(
    prices: Vec<f64>,
    zones: Vec<(usize, usize, f64, f64)>,
    indices: Vec<usize>,
    hist: Vec<f64>,
) -> Vec<Signal> {
    let mut out = Vec::new();
    if indices.last().is_some_and(|&i| i >= hist.len()) || indices.len() != prices.len() || indices.windows(2).any(|v| v[0] >= v[1]) {
        return out;
    }
    for (n, &(start, j, lo, hi)) in zones.iter().enumerate() {
        if j >= prices.len() || start > j {
            continue;
        }
        for (sign, label) in [(1., "买"), (-1., "卖")] {
            let p = |k: usize| prices[k] * sign;
            let top = (sign * lo).max(sign * hi);
            let bottom = (sign * lo).min(sign * hi);
            if j > start + 3 && j + 1 < prices.len() && p(j) > top && top < p(j + 1) && p(j + 1) < p(j) {
                out.push((j + 1, format!("三{label}"), None, Some(sign * top)));
            }
            if start == 0 || indices[start-1] < 34 || !trend_entry(&prices, &zones, n, start, -sign) {
                continue;
            }
            let area = |k: usize| {
                hist.iter()
                    .take(indices[k].saturating_add(1))
                    .skip(indices[k - 1].saturating_add(1))
                    .map(|x| (-sign * x).max(0.))
                    .sum::<f64>()
            };
            for k in start + 3..=j {
                if p(k-1) < bottom || p(k) >= bottom || (start..k).any(|t| p(t) <= p(k))
                    || !trend_entry(&prices, &zones, n, k, -sign) {
                    continue;
                }
                let (a, b) = (area(start), area(k));
                if b > 0. && b < a {
                    out.push((k, format!("一{label}"), Some(b / a), None));
                    if k + 2 < prices.len() && p(k) < p(k + 2) && p(k + 2) < p(k + 1) {
                        out.push((k + 2, format!("二{label}"), None, Some(prices[k])));
                        // Local B2S/S2S convention: only the next pullback after a
                        // strict second point, with an impulse past the prior swing.
                        if k + 4 < prices.len() && p(k+3) > p(k+1)
                            && p(k+4) > p(k+2) && p(k+4) < p(k+3) {
                            out.push((k+4, format!("类二{label}"), None, Some(prices[k+2])));
                        }
                    }
                }
            }
        }
    }
    out.sort_by_key(|signal| signal.0);
    out
}

/// The labels describe a historical pivot. It is only observable after a
/// subsequent opposite stroke. An intervening wick can invalidate it earlier.
#[pyfunction]
pub fn signal_state(
    bars: Vec<(i64, f64, f64)>,
    pivot: usize,
    buy: bool,
    level: f64,
    has_opposite: bool,
    stale: bool,
    has_basis: bool,
) -> (&'static str, Option<i64>) {
    if !has_basis || pivot >= bars.len() || !level.is_finite() {
        return ("unverified", None);
    }
    let crossed = |row: &&(i64, f64, f64)| if buy { row.2 <= level } else { row.1 >= level };
    if let Some(row) = bars.iter().skip(pivot + 1).find(crossed) {
        return ("invalid", Some(row.0));
    }
    if stale {
        return ("stale", None);
    }
    if !has_opposite {
        return ("pending", None);
    }
    ("candidate", None)
}
