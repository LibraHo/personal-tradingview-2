//! Compute evidence before cropping the chart. Visible anchors must never choose a different center.
use crate::market_v2::{chan_momentum, chan_signals, chan_zones, volume_signal};
use chrono::{DateTime, Timelike};
use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::{json, Value};

type Row = (i64, f64, f64, f64, f64, Option<f64>);
type Anchor = (usize, usize);
fn volume(rows: &[Row], period: &str, us: bool) -> Vec<Value> {
    let session = |r: &Row| {
        if matches!(period, "1d" | "1w" | "1mo") {
            return "整期";
        }
        let Some(t) = DateTime::from_timestamp(r.0, 0) else {
            return "未知";
        };
        let local = t.with_timezone(&if us {
            chrono_tz::America::New_York
        } else {
            chrono_tz::Asia::Shanghai
        });
        match local.hour() * 60 + local.minute() {
            240..570 => "盘前",
            570..=900 => "常规",
            901..960 if us => "常规",
            960..1200 => "盘后",
            _ => "夜盘",
        }
    };
    (rows.len().saturating_sub(4)..rows.len())
        .map(|i| {
            let row = &rows[i];
            let group = session(row);
            let mut vs: Vec<_> = rows[i.saturating_sub(40)..i]
                .iter()
                .rev()
                .filter(|r| session(r) == group)
                .filter_map(|r| r.5)
                .take(20)
                .collect();
            let n = vs.len();
            let mut item =
                json!({"session":group,"time":row.0,"volume":row.5,"samples":n,"state":"样本不足"});
            if let Some(v) = row.5.filter(|_| n >= 5) {
                vs.sort_by(f64::total_cmp);
                let base = (vs[n / 2] + vs[(n - 1) / 2]) / 2.;
                if base > 0. {
                    let range = row.2 - row.3;
                    let change = row.4 - row.1;
                    let (body, edge) = if range > 0. {
                        (change.abs() / range, (row.4 - row.3) / range)
                    } else {
                        (0., 0.5)
                    };
                    item["state"] = json!(volume_signal(v, base, body, edge, change));
                    item["median"] = json!(base);
                    item["multiple"] = json!((100. * v / base).round() / 100.);
                    item["body"] = json!((body * 1000.).round() / 1000.);
                    item["close_position"] = json!((edge * 1000.).round() / 1000.);
                }
            }
            item
        })
        .collect()
}

// A disconnected swing cannot be spliced into a confirmed path. Keep the
// observed suffix separate from center, signal and invalidation calculations.
fn observed_tail(rows: &[Row], start: Anchor) -> PyResult<Vec<(i64, f64)>> {
    let at = |(i, col): Anchor| (rows[i].0, if col == 2 { rows[i].2 } else { rows[i].3 });
    let mut path = vec![at(start)];
    let mut cursor = start.0;
    let end = rows.len() - 1;
    while cursor + 5 < end {
        let wicks: Vec<_> = rows[cursor..].iter().map(|r| (r.2, r.3)).collect();
        let local = crate::analysis_strokes::local_path(&wicks)?;
        if local.len() < 2 { break; }
        let base = cursor;
        for (i, col) in local {
            cursor = base + i;
            path.push(at((cursor, col)));
        }
    }
    // Preserve the intervening extremes even if the reversal has no valid
    // pair of fractals yet. Never invent timestamps or project future bars.
    if cursor + 1 < end {
        let span = cursor+1..end;
        let hi = span.clone().max_by(|&a,&b| rows[a].2.total_cmp(&rows[b].2)).unwrap();
        let lo = span.min_by(|&a,&b| rows[a].3.total_cmp(&rows[b].3)).unwrap();
        let last = path.last().unwrap().1;
        let mut turns = [(hi, 2), (lo, 3)];
        turns.sort_by_key(|p| p.0);
        for point in turns {
            let (t, v) = at(point);
            if t > path.last().unwrap().0 && (v > last.max(rows[end].4) || v < last.min(rows[end].4)) {
                path.push((t,v));
            }
        }
    }
    path.push((rows[end].0, rows[end].4));
    Ok(path)
}

fn report(
    rows: &[Row],
    anchors: &[Anchor],
    period: &str,
    us: bool,
    stale: bool,
    visible: usize,
) -> PyResult<Value> {
    let Some(last) = rows.last() else {
        return Ok(json!({}));
    };
    if visible > anchors.len()
        || anchors.windows(2).any(|a| a[0].0 >= a[1].0)
        || anchors
            .iter()
            .any(|&(i, c)| i >= rows.len() || !matches!(c, 2 | 3))
        || rows.windows(2).any(|r| r[0].0 >= r[1].0)
        || rows
            .iter()
            .any(|r| r.2 < r.3 || ![r.1, r.2, r.3, r.4].iter().all(|n| n.is_finite()))
    {
        return Err(PyValueError::new_err("缠论样本顺序、价格或笔端点异常"));
    }
    let offset = anchors.len() - visible;
    let ix: Vec<_> = anchors.iter().map(|a| a.0).collect();
    let prices: Vec<_> = anchors
        .iter()
        .map(|&(i, c)| if c == 2 { rows[i].2 } else { rows[i].3 })
        .collect();
    let zones = chan_zones(prices.clone());
    let signals = chan_signals(
        prices.clone(),
        zones.clone(),
        ix.clone(),
        chan_momentum(rows.iter().map(|r| r.4).collect()),
    );
    let time = |i: usize| rows[ix[i]].0;
    let strokes: Vec<_> = (offset..prices.len())
        .map(|i| (time(i), prices[i]))
        .collect();
    let mut active = vec![];
    let mut observations = vec![];
    for (i, kind, ratio, boundary) in signals {
        if i < offset {
            continue;
        }
        let buy = kind.ends_with('买');
        let level = boundary.unwrap_or(prices[i]);
        let mut p =
            json!({"index":i-offset,"kind":kind,"invalidation":level,"evaluated_at":last.0});
        if let Some(v) = ratio {
            p["area_ratio"] = json!((v * 1000.).round() / 1000.)
        }
        if let Some(v) = boundary {
            p["boundary"] = json!(v)
        }
        let mut valid = anchors[i].1 == if buy { 3 } else { 2 };
        let crossed = |r: &Row| if buy { r.3 <= level } else { r.2 >= level };
        if kind.starts_with('三') {
            // Only the first retest after departure from the original, fixed overlap.
            if let Some(&(a, _, lo, hi)) = zones.iter().find(|&&(a, j, lo, hi)| {
                j + 1 == i && a + 3 < j && level == if buy { hi } else { lo }
            }) {
                p["basis"] = json!({"low":lo,"high":hi,"start":time(a),"end":time(a+3)});
                p["exit_price"] = json!(prices[i - 1]);
                if a >= offset {
                    p["source_start"] = json!(a - offset);
                    p["source_end"] = json!(a + 3 - offset);
                    p["departure"] = json!(i - 1 - offset);
                }
                valid &= !rows[ix[i - 1] + 1..=ix[i]].iter().any(crossed);
            } else {
                valid = false
            }
        } else if kind.starts_with('二') {
            valid &= !rows[ix[i - 2] + 1..=ix[i]].iter().any(crossed);
        }
        let opposite = i + 1 < prices.len();
        if opposite {
            p["opposite_time"] = json!(time(i + 1))
        }
        let state = if !valid {
            "unverified"
        } else if let Some(r) = rows[ix[i] + 1..].iter().find(|r| crossed(r)) {
            p["invalid_at"] = json!(r.0);
            "invalid"
        } else if stale {
            "stale"
        } else if !opposite {
            "pending"
        } else {
            "candidate"
        };
        p["state"] = json!(state);
        if state == "candidate" {
            active.push(p)
        } else {
            observations.push(p)
        }
    }
    let mut platforms = vec![];
    let mut paths = vec![];
    for &(a, b, lo, hi) in &zones {
        if b < offset {
            continue;
        }
        let segment = &prices[a..=b];
        let low = segment.iter().copied().fold(f64::INFINITY, f64::min);
        let high = segment.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        platforms.push(
            json!({"start":a.saturating_sub(offset),"end":b-offset,"low":lo,"high":hi,
     "range_low":low,"range_high":high,"origin_time":time(a),"clipped":a<offset}),
        );
        if !stale {
            paths = vec![
                json!({"name":"向上延续","trigger":format!("放量站上 {hi}，回踩守住"),"invalid":format!("收回 {hi} 下方")}),
                json!({"name":"平台震荡","trigger":format!("回到参考中枢 {lo} – {hi}，量能回落"),"invalid":"放量突破中枢任一边界"}),
                json!({"name":"向下延续","trigger":format!("放量跌破 {lo}，反抽受阻"),"invalid":format!("收回 {lo} 上方")}),
            ];
        }
    }
    let mut out = json!({"period":period,"stale":stale,"as_of":last.0,"close":last.4,"strokes":strokes,
   "platforms":platforms,"candidates":active,"observations":observations,"volume":volume(rows,period,us)});
    if visible >= 2 {
        let start = anchors[anchors.len()-1];
        if start.0 + 1 < rows.len() {
            out["tail"] = json!(observed_tail(rows, start)?);
            out["tail_bars"] = json!(rows.len() - 1 - start.0);
        }
    }
    if !paths.is_empty() {
        out["paths"] = json!(paths)
    }
    Ok(out)
}

#[pyfunction]
pub fn chan_report(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
    anchors: Vec<Anchor>,
    period: &str,
    us: bool,
    stale: bool,
    visible: usize,
) -> PyResult<String> {
    let mut rows = Vec::with_capacity(bars.len()?);
    for r in bars.try_iter()? {
        let r = r?;
        rows.push((
            r.get_item(0)?.extract()?,
            r.get_item(1)?.extract()?,
            r.get_item(2)?.extract()?,
            r.get_item(3)?.extract()?,
            r.get_item(4)?.extract()?,
            r.get_item(5)?.extract()?,
        ));
    }
    py.allow_threads(|| report(&rows, &anchors, period, us, stale, visible).map(|v| v.to_string()))
}
