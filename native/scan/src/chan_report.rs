//! Compute evidence before cropping the chart. Visible anchors must never choose a different center.
use crate::market_v2::{trend_entry, chan_momentum, chan_signals, chan_zones, volume_signal};
use chrono::{DateTime, Timelike};
use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::{json, Value};

#[path = "chan_paths.rs"]
mod chan_paths;
#[path = "chan_audit.rs"]
mod chan_audit;

use nas_market_chan::Row;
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

// Compare same-direction legs on closed candles. The overlap is fixed by the
// first three legs, so later extensions cannot change a historical threshold.
fn divergence(
    rows: &[Row], anchors: &[Anchor], prices: &[f64], hist: &[f64],
    zones: &[(usize,usize,f64,f64)], offset: usize, stale: bool, disconnected: bool,
) -> Value {
    let mut hits = Vec::new();
    let mut scenarios = Vec::new();
    let last = rows.len()-1;
    let end = anchors.len();
    let area = |from:usize, to:usize, dir:f64| -> Option<f64> {
        if from < 34 || from >= to { return None; }
        let v = hist[from+1..=to].iter().map(|v| (v*dir).max(0.)).sum::<f64>();
        (v.is_finite() && v>0.).then_some(v)
    };
    let ix = |i:usize| anchors[i].0;
    let time = |i:usize| rows[ix(i)].0;
    let wick = |r:&Row,dir:f64| if dir>0. { r.2 } else { r.3 };
    for (n,&(a,b,lo,hi)) in zones.iter().enumerate() {
        if a < offset || hi <= lo {continue}
        for dir in [1.,-1.] {
            let side = if dir>0. {"top"} else {"bottom"};
            let edge = if dir>0. {hi} else {lo};
            let toward = |i:usize| i>0 && (prices[i]-prices[i-1])*dir>0.;
            let migrating = |k| trend_entry(prices, zones, n, k, dir);
            // A migrating pair uses the incoming leg. For a single platform
            // compare the two latest pushes in the same direction.
            let basis = |k:usize, migrated:bool| if migrated {a} else {k-2};
            let level = |k:usize| prices[a..k].iter().fold(edge,|v,&p|if (p-v)*dir>0. {p} else {v});
            for k in a+3..=b {
                let migrated=migrating(k);
                let r=basis(k,migrated);
                if !toward(k) || !toward(r) || (prices[k]-level(k))*dir<=0.
                    || (prices[k-1]-edge)*dir>0. {continue}
                let (Some(prev),Some(now)) = (area(ix(r-1),ix(r),dir),area(ix(k-1),ix(k),dir)) else {continue};
                if now>=prev {continue}
                let breach=rows[ix(k)+1..].iter().find(|row|(wick(row,dir)-prices[k])*dir>=0.);
                let state=if stale {"stale"} else if breach.is_some() {"invalid"}
                    else if k+1<end {"candidate"} else {"pending"};
                hits.push(json!({"side":side,"trend":migrated,"state":state,"index":k-offset,
                    "from":time(r-1),"to":time(r),"start":time(k-1),"pivot":time(k),
                    "prior":prices[r],"price":prices[k],"threshold":level(k),"edge":edge,
                    "area":now,"base":prev,"ratio":now/prev,"invalid_at":breach.map(|v|v.0),
                    "opposite":(k+1<end).then(||time(k+1))}));
            }
            if stale || n+1!=zones.len() {continue}
            let k=if toward(end-1) {end+1} else {end};
            let migrated=migrating(b);
            let r=basis(k,migrated);
            if !toward(r) {continue}
            let Some(prev)=area(ix(r-1),ix(r),dir) else {continue};
            let mut threshold=level(end);
            // Long disconnected tails cannot be counted as a single stroke.
            // Raise the next test level to account for any newer observed wick.
            let detached = disconnected || b+1<end || last-ix(end-1)>0 &&
                rows[ix(end-1)+1..].iter().any(|row| {
                    let side=if anchors[end-1].1==2 {1.} else {-1.};
                    (wick(row,side)-prices[end-1])*side>0.
                });
            let tracking = !detached && k==end && (prices[end-1]-edge)*dir<=0. &&
                last>ix(end-1);
            let extreme=rows[ix(end-1)+1..].iter().map(|r|wick(r,dir))
                .reduce(|a,b|if (b-a)*dir>0. {b} else {a});
            let current=if tracking {area(ix(end-1),last,dir)} else {None};
            let crossed=extreme.is_some_and(|v|(v-threshold)*dir>0.);
            let state=if !tracking {"next"} else if current.is_some_and(|v|v>=prev) {"strong"}
                else if crossed && current.is_some() {"forming"} else {"watch"};
            if !tracking {
                if let Some(v)=extreme.filter(|_|crossed){threshold=v;}
            }
            scenarios.push(json!({"side":side,"trend":migrated,"state":state,
                "threshold":threshold,"edge":edge,"base":prev,"area":current,
                "from":time(r-1),"to":time(r),"start":tracking.then(||time(end-1)),
                "extreme":tracking.then_some(extreme),"crossed":tracking && crossed}));
        }
    }
    hits.sort_by_key(|v| v["pivot"].as_i64());
    json!({"history":hits,"watch":scenarios})
}

// Compare *observable* structure across lookbacks. A matching stroke suffix
// is insufficient when a different earlier pivot seeded the current zone.
pub(crate) fn signature(bars: &Bound<'_, PyAny>,six:bool) -> PyResult<Option<Value>> {
    let Some(chain) = crate::analysis_strokes::history_anchors(bars.py(), bars, six)? else {
        return Ok(None);
    };
    let rows = read_rows(bars)?;
    let d = report(&rows, &chain, "", false, false, chain.len())?;
    let cores: Vec<_> = d["platforms"].as_array().into_iter().flatten().rev().take(2)
        .map(|z| json!([z["low"],z["high"],z["relation"]])).collect();
    let points: Vec<_> = ["candidates","observations"].into_iter()
        .flat_map(|key| d[key].as_array().into_iter().flatten())
        .filter_map(|p| {
            let i=p["index"].as_u64()? as usize;
            (i+7>=chain.len()).then(|| json!([d["strokes"][i],p["kind"],p["state"],
                p["invalidation"],p["first_time"],p["invalid_at"],p["basis"]["low"],p["basis"]["high"]]))
        }).collect();
    Ok(Some(json!([cores,points])))
}

// Each decision uses only the prefix available at that bar. A signal is active
// while it belongs to the latest pivot with an opposite stroke and remains valid.
// Reuse the chart's wick invalidation and trend checks, never backfill a pivot.
pub(super) fn scan_series(
    bars: &Bound<'_, PyAny>,
    line: &str,
    first: usize,
    period: &str,
    us: bool,
) -> PyResult<Vec<Option<u8>>> {
    let locked = line.strip_suffix("_LOCKED");
    let divergence = match locked {
        Some("DIV_TOP") => Some(("top", None)),
        Some("DIV_BOTTOM") => Some(("bottom", None)),
        Some("TREND_TOP") => Some(("top", Some(true))),
        Some("TREND_BOTTOM") => Some(("bottom", Some(true))),
        Some("RANGE_TOP") => Some(("top", Some(false))),
        Some("RANGE_BOTTOM") => Some(("bottom", Some(false))),
        _ => None,
    };
    let kind = match locked.unwrap_or(line) {
        _ if divergence.is_some() => "",
        "B1" => "一买", "B2" => "二买", "B2S" => "类二买", "B3" => "三买",
        "S1" => "一卖", "S2" => "二卖", "S2S" => "类二卖", "S3" => "三卖",
        _ => return Err(PyValueError::new_err("未知缠论信号")),
    };
    let count = bars.len()?;
    let mut rows: Vec<Row> = Vec::with_capacity(count);
    let mut open_tail = false;
    for item in bars.try_iter()? {
        let item = item?;
        if locked.is_some() {
            if !item.call_method1("get", ("confirmed", false))?.is_truthy()? {
                open_tail = true;
                continue;
            }
            if open_tail {
                return Err(PyValueError::new_err("已收盘缠论样本中存在未收盘数据"));
            }
        }
        let price = |key: &str| item.get_item(key)?.extract::<f64>();
        let (h,l,c) = (price("high")?, price("low")?, price("close")?);
        // Keep the original three-price series API for legacy operands only.
        let (time, o) = if locked.is_some() {
            (item.get_item("time")?.extract::<i64>()?, price("open")?)
        } else {
            (item.call_method1("get", ("time", rows.len()))?.extract::<i64>()?,
             item.call_method1("get", ("open", c))?.extract::<f64>()?)
        };
        if ![h,l,o,c].iter().all(|v| v.is_finite()) || h < o.max(c) || l > o.min(c)
            || rows.last().is_some_and(|prev| prev.0 >= time) {
            return Err(PyValueError::new_err("缠论时间顺序或价格无效"));
        }
        let volume = item.call_method1("get", ("volume",))?.extract::<Option<f64>>()?;
        if locked.is_some() && volume.is_some_and(|v| !v.is_finite() || v < 0.) {
            return Err(PyValueError::new_err("缠论成交量无效"));
        }
        rows.push((time,o,h,l,c,volume));
    }
    bars.py().allow_threads(|| {
        let mut out = vec![None; count];
        let mut session = nas_market_chan::Session::default();
        for end in (first + 1).max(80)..=rows.len() {
            let sample = &rows[end.saturating_sub(639)..end];
            if locked.is_some() {
                // Emit once at the proof bar, never at the retrospective pivot.
                // Replaying the same bar is deduplicated by scan_record_signals.
                let known = rows[end - 1].0;
                let (signals, divergences) = session.watch_events(sample);
                let active = if let Some((side, trend)) = divergence {
                    divergences.iter().any(|point|
                        point["known_bar"] == known && point["side"] == side
                        && trend.is_none_or(|t| point["trend"] == t))
                } else {
                    signals.iter().any(|point|
                        point["kind"] == kind && point["known_bar"] == known
                        && point["state"] == "confirmed")
                };
                let verified = active && (period.is_empty()
                    || !crate::chan_service::has_gap(sample, period, us));
                out[end - 1] = Some(u8::from(verified));
                continue;
            }
            let wicks: Vec<_> = sample.iter().map(|r| (r.2, r.3)).collect();
            let anchors = crate::analysis_strokes::local_path(&wicks)?;
            let n = anchors.len();
            let mut active = false;
            if n >= 6 {
                let prices: Vec<_> = anchors.iter().map(|&(i,c)| if c == 2 {sample[i].2} else {sample[i].3}).collect();
                let zones = chan_zones(prices.clone());
                let hist = chan_momentum(sample.iter().map(|r| r.4).collect());
                if chan_signals(prices, zones, anchors.iter().map(|a| a.0).collect(), hist)
                    .iter().any(|s| s.0 == n - 2 && s.1 == kind) {
                    let evidence = report(sample, &anchors, period, us, false, n)?;
                    active = evidence["candidates"].as_array().is_some_and(|v| v.iter()
                        .any(|p| p["index"] == n - 2 && p["kind"] == kind));
                }
            }
            out[end - 1] = Some(u8::from(active));
        }
        Ok(out)
    })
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
            .any(|r| r.2 < r.1.max(r.4) || r.3 > r.1.min(r.4)
                || ![r.1, r.2, r.3, r.4].iter().all(|n| n.is_finite())
                || r.5.is_some_and(|v| !v.is_finite() || v < 0.))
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
    let hist = chan_momentum(rows.iter().map(|r| r.4).collect());
    let signals = chan_signals(
        prices.clone(),
        zones.clone(),
        ix.clone(),
        hist.clone(),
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
        if kind.starts_with('一') {
            if let Some(&(a,_,lo,hi)) = zones.iter().find(|&&(a,b,_,_)| a+3<=i && i<=b) {
                p["compared_from"] = json!(time(a-1));
                p["basis"] = json!({"low":lo,"high":hi,"start":time(a),"end":time(a+3)});
                p["previous_extreme"] = json!(prices[a..i].iter().copied().reduce(
                    |x,y| if buy {x.min(y)} else {x.max(y)}).unwrap());
            }
        } else if kind.starts_with("类二") {
            p["second_time"] = json!(time(i-2));
            valid &= rows[ix[i-4]+1..=ix[i-2]].iter().all(|r|
                if buy { r.3>prices[i-4] } else { r.2<prices[i-4] });
        } else if kind.starts_with('二') {
            p["first_time"] = json!(time(i-2));
        }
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
        } else if kind.contains('二') {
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
    // A higher low or lower high alone does not establish a second point.
    // Report the most recent retest on each side without fabricating a signal.
    let mut retests = vec![];
    for i in (offset+2).max(prices.len().saturating_sub(2))..prices.len() {
        let buy = anchors[i].1==3;
        let held = if buy { prices[i]>prices[i-2] } else { prices[i]<prices[i-2] };
        if !held || anchors[i-2].1!=anchors[i].1 { continue; }
        let has_first = active.iter().chain(&observations).any(|p|
            p["index"]==i-2-offset && p["kind"]==if buy {"一买"} else {"一卖"});
        if !has_first {
            let intact=rows[ix[i-2]+1..].iter().all(|r| if buy {r.3>prices[i-2]} else {r.2<prices[i-2]});
            let early=intact && !stale && zones.iter().any(|&(a,b,lo,hi)| a+3<=i-2 && i-2<=b &&
                if buy {prices[i-2]<=lo && prices[i-1]>=hi} else {prices[i-2]>=hi && prices[i-1]<=lo});
            retests.push(json!({"early":early,"index":i-offset,"side":if buy {"B2"}else{"S2"},"time":time(i),
                "price":prices[i],"prior":prices[i-2],"prior_time":time(i-2)}));
        }
    }
    let mut platforms = vec![];
    let mut paths = vec![];
    let mut latest_relation = "first";
    for (zone_index, &(a, b, lo, hi)) in zones.iter().enumerate() {
        if b < offset {
            continue;
        }
        let segment = &prices[a..=b];
        let low = segment.iter().copied().fold(f64::INFINITY, f64::min);
        let high = segment.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        // Compare fixed three-stroke cores separately from surrounding swings.
        // The end of a departure stroke belongs to the next formation; exclude
        // this shared endpoint from the previous oscillation envelope.
        let relation = if zone_index == 0 {
            "first"
        } else {
            let (prev, end, pl, ph) = zones[zone_index - 1];
            let previous = &prices[prev..end];
            let outer_low = previous.iter().copied().fold(f64::INFINITY, f64::min);
            let outer_high = previous.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            if hi >= pl && ph >= lo {
                "overlapping"
            } else if high >= outer_low && outer_high >= low {
                "expansion"
            } else if lo > ph {
                "higher"
            } else {
                "lower"
            }
        };
        latest_relation = relation;
        // Preserve the structural anchor for signal calculations. Draw the band
        // from the first wick touching it on the incoming leg. If a gap skips
        // the entire band, start at the first turn instead of inventing a bar.
        let band_start = rows[ix[a]..=ix[a + 1]]
            .iter()
            .find(|bar| bar.2 >= lo && bar.3 <= hi)
            .map_or(time(a + 1), |bar| bar.0);
        // The preceding stroke can also be a departure from the prior
        // center. Keep its historical touch separate from the three-leg seed.
        let entry = if a > offset {
            nas_market_chan::entry_touch(rows, (ix[a-1], prices[a-1]), (ix[a], prices[a]), lo, hi)
        } else { None };
        platforms.push(
            json!({"entry_start":entry,"formed_bar":time(a+3),"relation":relation,"extensions":b-a-3,"start":a.saturating_sub(offset),"end":b-offset,"low":lo,"high":hi,
     "range_low":low,"range_high":high,"band_start":band_start,"origin_time":time(a),"clipped":a<offset}),
        );
        if !stale {
            paths = chan_paths::conditions(lo, hi, last.4, &prices[a.max(offset)..]);
        }
    }
    let mut out = json!({"period":period,"stale":stale,"as_of":last.0,"close":last.4,"strokes":strokes,
   "retests":retests,"platforms":platforms,"candidates":active,"observations":observations,"volume":volume(rows,period,us)});
    if visible >= 2 {
        let start = anchors[anchors.len()-1];
        if start.0 + 1 < rows.len() {
            out["tail"] = json!(observed_tail(rows, start)?);
            out["tail_bars"] = json!(rows.len() - 1 - start.0);
        }
    }
    let disconnected = out["tail"].as_array().is_some_and(|tail|tail.len()>4);
    if !period.is_empty() {
        out["segments"]=json!(crate::chan_segments::segments(&prices,offset));
        if !zones.is_empty() && visible>0 {
            out["histogram"]=json!(rows.iter().zip(&hist).skip(ix[offset]).map(|(r,h)|(r.0,h)).collect::<Vec<_>>());
        }
        out["trend"] = json!(match latest_relation {
            _ if zones.is_empty() => "未成形",
            "higher" => "上升趋势",
            "lower" => "下降趋势",
            "expansion" => "核心区分离，外围重叠，可能扩张",
            _ => "盘整"
        });
    }
    out["divergence"] = divergence(rows, anchors, &prices, &hist, &zones, offset, stale, disconnected);
    if !paths.is_empty() {
        if let Some(&(_, _, lo, hi)) = zones.last() {
            out["last_range"] = json!([last.3, last.2]);
            out["branches"] = json!([chan_paths::branches(lo,hi,last.4,true),
                                      chan_paths::branches(lo,hi,last.4,false)]);
        }
        out["paths"] = json!(paths)
    }
    Ok(out)
}

#[pyfunction(signature=(bars, anchors, period, us, stale, visible, visual=false, audit=false))]
pub fn chan_report(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
    anchors: Vec<Anchor>,
    period: &str,
    us: bool,
    stale: bool,
    visible: usize,
    visual: bool,
    audit: bool,
) -> PyResult<String> {
    let rows = read_rows(bars)?;
    py.allow_threads(|| {
        let mut result = report(&rows, &anchors, period, us, stale, visible)?;
        if !rows.is_empty() {
            result["analysis"] = crate::chan_service::analysis(&rows, period, us, stale);
        }
        if audit {
            result["audit"] = chan_audit::audit(&rows, &anchors, &result);
        }
        if visual && !rows.is_empty() {
            result["pen_divergences"] = Value::Array(nas_market_chan::reference_pen_divergences(
                &rows, &anchors[anchors.len() - visible..],
            ));
            let ranges: Vec<_> = rows.iter().map(|r| (r.2, r.3)).collect();
            let times: Vec<_> = rows.iter().map(|r| r.0).collect();
            result["inclusion"] = crate::analysis_strokes::inclusion_view(&ranges, &times)?;
        }
        Ok(result.to_string())
    })
}

pub(crate) fn read_rows(bars: &Bound<'_, PyAny>) -> PyResult<Vec<Row>> {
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
    Ok(rows)
}

// Lesson 53 allows a second point without a same-level first point.
// Five-minute screen only. A full crossing of an established center is
// our conservative filter. Minute strokes approximate sublevel moves.
#[pyfunction]
#[pyo3(signature=(bars,lower,us,six=false))]
pub fn chan_retest_checks(py: Python<'_>, bars: &Bound<'_, PyAny>,
    lower: &Bound<'_, PyAny>, us: bool,six:bool) -> PyResult<String> {
    let upper = read_rows(bars)?;
    let Some(last) = upper.last() else { return Ok("[]".into()) };
    let cutoff = last.0;
    let rows = read_rows(lower)?;
    if rows.windows(2).any(|w| w[0].0 >= w[1].0) { return Ok("[]".into()) }
    let n = rows.partition_point(|r| r.0<=cutoff);
    let rows = &rows[..n];
    if rows.last().map(|r| r.0)!=Some(cutoff) ||
        rows.iter().any(|r| !r.2.is_finite() || !r.3.is_finite() || r.2<r.3) { return Ok("[]".into()) }
    let sliced=lower.get_item(pyo3::types::PySlice::new(py,0,n as isize,1))?;
    let Some(micro)=crate::analysis_strokes::history_anchors(py,&sliced,six)? else {return Ok("[]".into())};
    let Some(chain)=crate::analysis_strokes::history_anchors(py,bars,six)? else {return Ok("[]".into())};
    let px: Vec<_>=chain.iter().map(|&(i,c)| if c==2 {upper[i].2} else {upper[i].3}).collect();
    let zones=chan_zones(px.clone());
    let mut checks=vec![];
    let stamp=|i:usize| upper[chain[i].0].0;
    let locate=|i:usize| micro.iter().position(|&(j,c)| {
        let t=rows[j].0;
        let value=if c==2 {rows[j].2} else {rows[j].3};
        c==chain[i].1 && t>stamp(i)-300 && t<=stamp(i) && (value-px[i]).abs()<1e-6
    });
    for i in chain.len().saturating_sub(2).max(2)..chain.len() {
        let a=i-2;
        let buy=chain[i].1==3;
        let side=if buy {1.} else {-1.};
        if (px[i]-px[a])*side<=0. {continue}
        let Some(&(_,_,lo,hi))=zones.iter().rev().find(|&&(start,end,lo,hi)|
            start+3<=a && a<=end && hi>lo) else {continue};
        if !(if buy {px[a]<=lo && px[a+1]>=hi} else {px[a]>=hi && px[a+1]<=lo}) {continue}
        let (Some(x),Some(y),Some(z))=(locate(a),locate(a+1),locate(i)) else {continue};
        if !(x<y && y<z) {continue}
        let start=micro[x].0;
        // Same-session evidence only. Allow the exchange lunch recess.
        if rows[start..].windows(2).any(|w| {
            let gap=w[1].0-w[0].0;
            gap!=60 && !(!us && w[0].0.rem_euclid(86400)==12600 && gap==5460)
        }) {continue}
        let crossed=|r:&Row| if buy {r.3<=px[a]} else {r.2>=px[a]};
        if rows[start+1..].iter().any(crossed) || upper[chain[a].0+1..].iter().any(crossed) {continue}
        let established=y-x>=3 && z-y>=3 && z+1<micro.len();
        checks.push(json!({"time":stamp(i),"prior_time":stamp(a),"kind":if buy {"二买"}else{"二卖"},
            "state":if established {"candidate"} else {"pending"},"invalidation":px[a],
            "evaluated_at":cutoff,"method":"minute_retest","legs":[y-x,z-y],
            "lower_turns":[rows[start].0,rows[micro[y].0].0,rows[micro[z].0].0],
            "lower_opposite":micro.get(z+1).map(|t|rows[t.0].0)}));
    }
    Ok(Value::Array(checks).to_string())
}
