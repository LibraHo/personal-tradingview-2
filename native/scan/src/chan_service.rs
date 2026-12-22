//! Service boundary. Candle timestamps identify the provider's bars. They
//! are never wall-clock fill times. Only closed OHLCV rows enter the engine.
use chrono::{DateTime, Timelike};
use nas_market_chan::{analyze_for_report, Row, ENGINE_VERSION};
use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::{json, Value};

fn zone(us: bool) -> chrono_tz::Tz {
    if us {
        chrono_tz::America::New_York
    } else {
        chrono_tz::Asia::Shanghai
    }
}

#[pyfunction]
#[pyo3(signature=(stamp,now,period,us,regular,confirmed=None,label=None,overnight=false))]
pub fn chan_tail_closed(
    stamp: i64,
    now: i64,
    period: &str,
    us: bool,
    regular: bool,
    confirmed: Option<bool>,
    label: Option<&str>,
    overnight: bool,
) -> bool {
    if stamp > now {
        return false;
    }
    if let Some(done) = confirmed {
        return done;
    }
    let Some(width) = period.strip_suffix('m').and_then(|v| v.parse::<i64>().ok()) else {
        return false;
    };
    let (Some(t), Some(at)) = (
        DateTime::from_timestamp(stamp, 0),
        DateTime::from_timestamp(now, 0),
    ) else {
        return false;
    };
    let t = t.with_timezone(&zone(us));
    let at = at.with_timezone(&zone(us));
    if !(1..=240).contains(&width) {
        return false;
    }
    // An overnight US bucket can straddle local midnight. A date change
    // alone does not close it. Unknown labels are treated conservatively.
    if us && overnight && t.hour() >= 20 && label != Some("end") {
        return now - stamp >= width * 60;
    }
    if t.date_naive() < at.date_naive() {
        return true;
    }
    let minute = |d: chrono::DateTime<chrono_tz::Tz>| i64::from(d.hour() * 60 + d.minute());
    let start = minute(t);
    // Without label metadata stay conservative. A regular-session short
    // terminal bar (including 15:30–16:00 US) seals at the session boundary.
    let close = match (us, regular, start) {
        (true, true, _) => 960,
        (true, false, _) => 1200,
        (false, _, _) if width == 240 => 900,
        (false, _, 570..=690) => 690,
        (false, _, _) => 900,
    };
    if label == Some("end") {
        return true;
    }
    if start == close && label.is_none() {
        return true;
    }
    if !us && width == 240 && minute(at) < close {
        return false;
    }
    if label == Some("start") && now - stamp >= width * 60 {
        return true;
    }
    regular && start >= 570 && start < close && minute(at) >= close
}

fn gaps(rows: &[Row], period: &str, us: bool, stale: bool) -> Vec<String> {
    let times = rows
        .iter()
        .filter_map(|r| DateTime::from_timestamp(r.0, 0))
        .map(|t| {
            t.with_timezone(&zone(us))
                .naive_local()
                .and_utc()
                .timestamp()
        })
        .collect::<Vec<_>>();
    crate::market_v2::sample_issues(times, period, us, stale, 0)
}

pub(crate) fn has_gap(rows: &[Row], period: &str, us: bool) -> bool {
    !gaps(rows, period, us, false).is_empty()
}

pub(crate) fn analysis(rows: &[Row], period: &str, us: bool, stale: bool) -> Value {
    let mut result = analyze_for_report(rows);
    let mut issues = gaps(rows, period, us, stale);
    if result.get("error").is_some() {
        issues.push("无效行情".into());
    }
    let has = |key: &str| result[key].as_array().is_some_and(|x| !x.is_empty());
    let recursive = result["levels"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|x| x["centers"].as_array().is_some_and(|c| !c.is_empty()));
    let ready = issues.is_empty();
    let capabilities = json!({"pens":has("pens"),"segments":has("segments"),"centers":has("centers"),
        "recursive":recursive,"divergence":has("centers") && rows.len()>34,
        "signals":ready && has("centers")});
    if !has("pens") {
        issues.push("尚无已锁定笔".into());
    }
    if rows.len() <= 34 {
        issues.push("MACD 比较预热不足".into());
    }
    result["capabilities"] = capabilities;
    result["data_quality"] = json!({"stale":stale,"count":rows.len(),"issues":issues,
        "first_bar":rows.first().map(|r|r.0),"last_bar":rows.last().map(|r|r.0)});
    result["engine_version"] = json!(ENGINE_VERSION);
    result["period"] = json!(period);
    let refs: &[&str] = match period {
        "5m" => &["1m"],
        "15m" => &["5m", "1m"],
        "30m" => &["15m", "5m"],
        "60m" => &["30m", "15m"],
        "120m" => &["60m", "30m"],
        "240m" => &["120m", "60m"],
        "1d" => &["60m", "30m"],
        "1w" => &["1d"],
        "1mo" => &["1w", "1d"],
        _ => &[],
    };
    result["suggested_periods"] = json!(refs);
    result["clock"] = json!("closed_bar_label");
    if !ready {
        for p in result["signals"].as_array_mut().into_iter().flatten() {
            if p["state"] == "confirmed" {
                p["state"] = json!(if stale { "stale" } else { "unverified" });
            }
        }
    }
    result
}

fn decode(s: &str) -> PyResult<Value> {
    serde_json::from_str(s).map_err(|e| PyValueError::new_err(e.to_string()))
}

// Apply optional minute evidence only to the unresolved retest it actually
// witnesses. Keep the primary engine's invalidation and candidate ordering.
#[pyfunction]
pub fn chan_policy(evidence: &str, checks: &str, policy: &str) -> PyResult<String> {
    let mut d = decode(evidence)?;
    let checks = decode(checks)?;
    if !matches!(policy, "strict" | "balanced" | "early") {
        return Err(PyValueError::new_err("未知缠论策略"));
    }
    if policy != "strict" && d["stale"] == false {
        for check in checks.as_array().into_iter().flatten() {
            let Some(pos) = d["retests"].as_array().and_then(|v| {
                v.iter().position(|p| {
                    p["time"] == check["time"] && p["prior_time"] == check["prior_time"]
                })
            }) else {
                continue;
            };
            let Some(index) = d["strokes"]
                .as_array()
                .and_then(|v| v.iter().position(|p| p[0] == check["time"]))
            else {
                continue;
            };
            d["retests"].as_array_mut().unwrap().remove(pos);
            if ["candidates", "observations"].iter().any(|&key| {
                d[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|p| p["index"] == index && p["kind"] == check["kind"])
            }) {
                continue;
            }
            let mut point = check.clone();
            point["index"] = json!(index);
            let key = if point["state"] == "candidate" {
                "candidates"
            } else {
                "observations"
            };
            if let Some(points) = d[key].as_array_mut() {
                points.push(point);
                points.sort_by_key(|x| x["index"].as_u64());
            }
        }
        if policy == "early" {
            let early: Vec<_> = d["retests"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|x| x["early"] == true)
                .map(|x| {
                    json!({"index":x["index"],"state":"pending","method":"early",
                    "kind":if x["side"]=="B2" {"二买"} else {"二卖"},"invalidation":x["prior"]})
                })
                .collect();
            if let Some(points) = d["observations"].as_array_mut() {
                points.extend(early);
            }
        }
    }
    Ok(d.to_string())
}

// Keep reference frames independent. Truncation happens before computing
// pivots, so a later lower-period extremum cannot rewrite an older report.
#[pyfunction]
pub fn chan_context(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
    period: &str,
    us: bool,
    cutoff: i64,
    start: i64,
    end: i64,
) -> PyResult<String> {
    let rows = crate::chan_report::read_rows(bars)?;
    if rows.windows(2).any(|p| p[0].0 >= p[1].0) {
        return Err(PyValueError::new_err("参考周期时间重复或倒序"));
    }
    let count = rows.partition_point(|r| r.0 <= cutoff);
    if count == 0 {
        return Ok(json!({"period":period,"status":"insufficient"}).to_string());
    }
    py.allow_threads(|| {
        let d = analysis(&rows[..count], period, us, false);
        let within = |p: &&Value| {
            p["from"].as_i64().is_some_and(|x| x >= start)
                && p["to"].as_i64().is_some_and(|x| x <= end)
        };
        let pens: Vec<_> = d["pens"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(within)
            .collect();
        let latest = |k: &str| d[k].as_array().and_then(|v| v.last());
        let events: Vec<_> = d["signals"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| {
                x["state"] == "confirmed"
                    && x["time"].as_i64().is_some_and(|t| t >= start && t <= end)
            })
            .collect();
        Ok(
            json!({"period":period,"as_of":rows[count-1].0,"data_quality":d["data_quality"],
            "status":if !d["data_quality"]["issues"].as_array().is_some_and(|x|x.is_empty()) || pens.is_empty() {"insufficient"} else {"observed"},
            "interval":[start,end],"inside_pens":pens,"inside_signals":events,
            "last_pen":latest("pens"),"last_center":latest("centers"),
            "last_segment":latest("segments")})
            .to_string(),
        )
    })
}

/// Shallow-copy before slicing. ReportContext and the chart share the source.
/// Keep original indices with offsets so a clipped center is never renumbered.
pub(crate) fn compact_for_ai(frame: &Bound<'_, PyAny>) -> PyResult<()> {
    use pyo3::types::{PyDict, PySlice};
    let Some(s) = frame.downcast::<PyDict>()?.get_item("structure")? else {
        return Ok(());
    };
    let Ok(s) = s.downcast::<PyDict>() else {
        return Ok(());
    };
    let Some(full) = s.get_item("analysis")? else {
        return Ok(());
    };
    let copy = s.copy()?;
    let out = PyDict::new(frame.py());
    for name in [
        "period",
        "engine_version",
        "profile",
        "clock",
        "data_quality",
        "capabilities",
        "tail",
    ] {
        if let Some(value) = full.downcast::<PyDict>()?.get_item(name)? {
            out.set_item(name, value)?;
        }
    }
    let offsets = PyDict::new(frame.py());
    for (name, n) in [
        ("pens", 6),
        ("segments", 3),
        ("centers", 3),
        ("divergences", 3),
        ("signals", 5),
    ] {
        let list = full.get_item(name)?;
        offsets.set_item(name, list.len()?.saturating_sub(n))?;
        out.set_item(
            name,
            list.get_item(PySlice::new(frame.py(), -(n as isize), isize::MAX, 1))?,
        )?;
    }
    out.set_item("offsets", offsets)?;
    let levels = PyDict::new(frame.py());
    for item in full.get_item("levels")?.try_iter()? {
        let item = item?;
        let centers = item.get_item("centers")?;
        if centers.len()? > 0 {
            levels.set_item(item.get_item("level")?.str()?, centers.get_item(-1)?)?;
        }
    }
    out.set_item("last_center_by_level", levels)?;
    copy.set_item("analysis", out)?;
    frame.set_item("structure", copy)
}
