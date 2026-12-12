//! Monitor editor schedules and live session states, including the legacy close-only schedule.
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::cell::RefCell;

const CN: &str = "Asia/Shanghai";
const US: &str = "America/New_York";
const SECTIONS: [(&str, &str); 2] = [("09:30", "11:30"), ("13:00", "15:00")];
const BEIJING_MINUTES: i32 = 480;
const DAYS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn market_list(m: &str) -> &[&str] {
    match m {
        "mixed" => &["CN", "US"],
        "US" => &["US"],
        _ => &["CN"],
    }
}
fn zone(m: &str) -> &str {
    if m == "US" {
        US
    } else {
        CN
    }
}
fn close(m: &str) -> &str {
    if m == "US" {
        "16:00"
    } else {
        "15:00"
    }
}
fn legacy_close(m: &str) -> &str {
    if m == "US" {
        "16:05"
    } else {
        "15:05"
    }
}
fn window(a: &str, b: &str) -> Value {
    json!({"start":a,"end":b})
}
fn regular(m: &str) -> Value {
    if m == "US" {
        json!([window("09:30", close(m))])
    } else {
        Value::Array(SECTIONS.map(|(a, b)| window(a, b)).into())
    }
}

// Presets refer to shared window objects. The editor clones only on edit.
fn presets() -> Value {
    let cn = regular("CN");
    let us = regular("US");
    json!({
        "zones":{"CN":zone("CN"),"US":zone("US")},
        "markets":{"CN":market_list("CN"),"US":market_list("US"),"mixed":market_list("mixed")},
        "close":{"CN":close("CN"),"US":close("US")},
        "beijingMinutes":BEIJING_MINUTES,
        "parts":{
            "morning":cn[0],"afternoon":cn[1],
            "review":{"start":close("CN"),"end":"16:00","basis":"close"},
            "regular":us[0],"pre":window("04:00","09:30"),"post":window(close("US"),"20:00"),
            "night":window("20:00","04:00")
        },
        "CN":[["常规交易",["morning","afternoon"]],["仅上午",["morning"]],["仅下午",["afternoon"]],
              ["盘后复查",["review"]],["常规及盘后复查",["morning","afternoon","review"]]],
        "US":[["常规交易",["regular"]],["盘前",["pre"]],["盘后",["post"]],["夜盘",["night"]],
              ["常规及盘后",["regular","post"]],["盘前至盘后",["pre","regular","post"]],
              ["全时段",["pre","regular","post","night"]]]
    })
}
fn windows(v: &Value, m: &str) -> Value {
    let w = &v["session_windows"][m];
    if w.is_null() {
        regular(m)
    } else {
        w.clone()
    }
}
fn minute(t: &str) -> Option<i32> {
    let b = t.as_bytes();
    if b.len() != 5 || b[2] != b':' || ![b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let hour = i32::from((b[0] - 48) * 10 + b[1] - 48);
    let min = i32::from((b[3] - 48) * 10 + b[4] - 48);
    (hour < 24 && min < 60).then_some(hour * 60 + min)
}
fn shifted(min: i32, offset: i32) -> (String, i32) {
    let absolute = min + offset;
    let within = absolute.rem_euclid(1440);
    (
        format!("{:02}:{:02}", within / 60, within % 60),
        absolute.div_euclid(1440),
    )
}
fn beijing_shift(offset: &Value) -> i32 {
    BEIJING_MINUTES - offset.as_i64().unwrap_or_default() as i32
}

// During editing a clock may be incomplete. Keep V1's slice-based numeric
// conversion for those drafts; saved schedules still require a valid HH:MM.
fn window_clock(time: &str, offset: i32) -> String {
    let min = minute(time).or_else(|| {
        let number = |part: &str| {
            if part.trim().is_empty() {
                Some(0)
            } else {
                part.trim().parse::<i32>().ok()
            }
        };
        let hour = number(time.get(..2).unwrap_or(time))?;
        let minute = number(time.get(3..).unwrap_or(""))?;
        hour.checked_mul(60)?.checked_add(minute)
    });
    min.map_or_else(|| "NaN:NaN".into(), |v| shifted(v, offset).0)
}

fn beijing_windows(market: &str, rows: &Value, offset: i32) -> Value {
    Value::Array(
        items(rows)
            .iter()
            .map(|row| {
                if market == "CN" || row["timezone"] == CN {
                    Value::Null
                } else {
                    json!([
                        window_clock(s(&row["start"]), offset),
                        window_clock(s(&row["end"]), offset)
                    ])
                }
            })
            .collect(),
    )
}

fn groups(schedule: &Value, offset: i32) -> Vec<(Vec<i64>, Vec<String>)> {
    let mut groups: IndexMap<Vec<i64>, Vec<String>> = IndexMap::new();
    for t in items(&schedule["times"]) {
        let Some(min) = minute(s(t)) else {
            continue;
        };
        let (clock, day) = shifted(min, offset);
        let mut weekdays: Vec<_> = items(&schedule["weekdays"])
            .iter()
            .map(|x| (x.as_i64().unwrap_or(0) + i64::from(day) + 7) % 7)
            .collect();
        weekdays.sort_by_key(i64::to_string);
        groups.entry(weekdays).or_default().push(clock);
    }
    groups.into_iter().collect()
}
fn schedule_label(groups: Vec<(Vec<i64>, Vec<String>)>) -> String {
    let label = |d: i64| DAYS.get(d as usize).copied().unwrap_or("");
    groups
        .iter()
        .map(|(days, times)| {
            let weekdays = if days.len() == 7 {
                "每天".into()
            } else if days.len() > 2
                && days
                    .iter()
                    .enumerate()
                    .all(|(i, d)| *d == days[0] + i as i64)
            {
                format!("周{}至周{}", label(days[0]), label(days[days.len() - 1]))
            } else {
                format!(
                    "周{}",
                    days.iter()
                        .map(|d| label(*d))
                        .collect::<Vec<_>>()
                        .join("、")
                )
            };
            format!("{weekdays} {}", times.join("、"))
        })
        .collect::<Vec<_>>()
        .join("；")
}
fn issue(rows: &Value, market: &str) -> &'static str {
    let rows = items(rows);
    if !(1..=8).contains(&rows.len()) {
        return "每个市场可设置 1–8 个检查时段。";
    }
    let mut spans = Vec::new();
    for w in rows {
        let (Some(start), Some(end)) = (minute(s(&w["start"])), minute(s(&w["end"]))) else {
            return "请填写每个时段的起止时间。";
        };
        if start == end {
            return "起止时间须不同。";
        }
        let review = w["basis"] == "close";
        if review {
            if market != "CN" || start < 900 || end <= start {
                return "盘后复查须在 15:00 或以后开始，并在当天结束。";
            }
        } else if market == "CN"
            && !(start < end && ((start < 690 && end > 570) || (start < 900 && end > 780)))
        {
            return "A 股时段不能跨日，盘中须覆盖上午或下午的交易时间。收盘后请选择「盘后复查」。";
        }
        if end < start {
            spans.push((review, start, 1440));
            if end != 0 {
                spans.push((review, 0, end));
            }
        } else {
            spans.push((review, start, end));
        }
    }
    spans.sort_by_key(|&(review, start, _)| (review, start));
    if spans
        .windows(2)
        .any(|p| p[0].0 == p[1].0 && p[1].1 < p[0].2)
    {
        "检查时段有重叠，请调整起止时间。"
    } else {
        ""
    }
}
fn mainland_parts(w: &Value) -> Vec<Value> {
    let mut parts = vec![];
    for (index, row) in items(w).iter().enumerate() {
        if row["basis"] == "close" {
            parts.push(json!(index));
            continue;
        }
        for (a, b) in SECTIONS {
            let start = a.max(s(&row["start"]));
            let end = b.min(s(&row["end"]));
            if start < end {
                parts.push(json!([start, end]));
            }
        }
    }
    parts
}
fn effective(v: &Value, m: &str) -> Value {
    let w = windows(v, m);
    if m == "US" {
        return w;
    }
    Value::Array(
        mainland_parts(&w)
            .into_iter()
            .map(|part| match part.as_u64() {
                Some(i) => w[i as usize].clone(),
                None => window(s(&part[0]), s(&part[1])),
            })
            .collect(),
    )
}
fn contains(clock: &Value, rows: &Value, include_end: bool) -> bool {
    items(rows).iter().any(|r| {
        let (a, b) = (&r["start"], &r["end"]);
        if clock == b {
            return include_end;
        }
        let Some(t) = clock.as_str() else {
            return false;
        };
        let (a, b) = (s(a), s(b));
        if a < b {
            a <= t && t < b
        } else {
            t >= a || t < b
        }
    })
}
pub(super) fn state(v: &Value, enabled: bool, market: &str, clocks: &Value) -> &'static str {
    if !enabled {
        return "已暂停";
    }
    let schedule = &v["schedule"];
    for &m in market_list(market) {
        let tz = s(&schedule["timezone"]);
        let source = match tz {
            CN => Some("CN"),
            US => Some("US"),
            _ => None,
        };
        let times = items(&schedule["times"]);
        let inclusive = !schedule.is_null()
            && source.is_none_or(|z| {
                times.contains(&clocks[z])
                    || (v["session_windows"].is_null()
                        && z == m
                        && clocks[m] == close(m)
                        && times.iter().any(|t| t == legacy_close(m)))
            });
        let w = effective(v, m);
        let clock = &clocks[if w[0]["timezone"] == CN { "CN" } else { m }];
        if contains(clock, &w, inclusive) {
            return "已启用";
        }
    }
    "时段外等待"
}
fn timing_issue(v: &Value, m: &str, expiry_valid: bool) -> &'static str {
    let schedule = &v["schedule"];
    if v["validity"]["mode"] == "until" && !expiry_valid {
        return "请选择晚于当前时间的北京时间截止时刻。";
    }
    if !schedule.is_null() {
        let times = items(&schedule["times"]);
        if times.is_empty() || times.len() > 24 || times.iter().any(|x| minute(s(x)).is_none()) {
            return "固定时刻请填写 1–24 个 HH:MM 时间。";
        }
        if items(&schedule["weekdays"]).is_empty() {
            return "请至少选择一个执行星期。";
        }
    } else {
        let period = v["interval_seconds"].as_f64().unwrap_or(f64::NAN);
        if period.fract() != 0. || !(30.0..=86400.).contains(&period) {
            return "检查间隔须为 30–86400 秒。";
        }
    }
    for &market in market_list(m) {
        let problem = issue(&windows(v, market), market);
        if !problem.is_empty() {
            return problem;
        }
    }
    ""
}
fn project(op: &str, args: &Value) -> Value {
    let a = &args[0];
    let b = &args[1];
    match op {
        "presets" => presets(),
        "beijingWindows" => beijing_windows(s(a), b, beijing_shift(&args[2])),
        "wallMillis" => a.as_f64().filter(|n| *n != 0.).map_or(Value::Null, |v| {
            json!((v + f64::from(BEIJING_MINUTES) * 60.) * 1000.)
        }),
        "wallValid" => json!(s(a).len() == 16 && a == b),
        "validityLabel" => match s(a) {
            "once" => json!("一次性 · 首次命中后失效"),
            "until" => {
                let label = if s(b).is_empty() {
                    "待填写".to_owned()
                } else {
                    s(b).replace('T', " ")
                };
                json!(format!("截止至 {label}（北京）"))
            }
            _ => json!("一直有效"),
        },
        "notice" => json!(crate::monitor_status::notice(a)),
        "monitorState" => crate::monitor_status::monitor_state(a, s(b), &args[2]),
        "lastResult" => crate::monitor_status::last_result(a),
        "groups" => Value::Array(
            groups(a, beijing_shift(b))
                .into_iter()
                .map(|(weekdays, times)| json!({"weekdays":weekdays,"times":times}))
                .collect(),
        ),
        "scheduleLabel" => json!(schedule_label(groups(a, beijing_shift(b)))),
        "windowIssue" => json!(issue(a, s(b))),
        "timingIssue" => {
            let valid = args[2]
                .as_f64()
                .zip(args[3].as_f64())
                .is_some_and(|(expires, now)| expires > now);
            json!(timing_issue(a, s(b), valid))
        }
        "sessionState" => json!(state(a, b == true, s(&args[2]), &args[3])),
        "contains" => json!(contains(a, b, args[2] == true)),
        "mainlandParts" => Value::Array(mainland_parts(a)),
        "editorTimes" => {
            for &m in market_list(s(b)) {
                if a["session_windows"].is_null() && a["schedule"]["timezone"] == zone(m) {
                    let mut times = vec![];
                    for t in items(&a["schedule"]["times"]) {
                        let v = if t == legacy_close(m) {
                            json!(close(m))
                        } else {
                            t.clone()
                        };
                        if !times.contains(&v) {
                            times.push(v);
                        }
                    }
                    return Value::Array(times);
                }
            }
            Value::Null
        }
        "sessionLabel" => json!(items(a)
            .iter()
            .map(|w| {
                let start = s(&w["start"]);
                let end = s(&w["end"]);
                format!(
                    "{}{start}–{}{end}",
                    if w["basis"] == "close" {
                        "盘后复查 "
                    } else {
                        ""
                    },
                    if start > end { "次日 " } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join("、")),
        _ => Value::Null,
    }
}
thread_local! {static BUFFER:RefCell<(Vec<u8>,Vec<u8>)>=RefCell::default();}
#[no_mangle]
pub extern "C" fn monitor_timing_input(len: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|(bytes, _)| {
        bytes.resize(len, 0);
        bytes.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn monitor_timing_view() -> *const u8 {
    BUFFER.with_borrow_mut(|(input, output)| {
        let args: Value = serde_json::from_slice(input).unwrap_or(Value::Null);
        *output = serde_json::to_vec(&project(s(&args[0]), &args[1])).unwrap();
        output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn monitor_timing_len() -> usize {
    BUFFER.with_borrow(|(_, bytes)| bytes.len())
}
