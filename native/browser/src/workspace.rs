//! A workspace keeps its last confirmed snapshot separate from the one being
//! saved. Reverting an edit while a PUT is in flight must schedule a second PUT.
use crate::{
    chart_feed::long_period,
    scan_panel::{items, string},
};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::HashSet, mem};

#[derive(Default)]
struct Workspace {
    input: Vec<u8>,
    output: Vec<u8>,
    saved: Option<Vec<u8>>,
    pending: Option<Vec<u8>>,
    revision: f64,
    failures: u8,
}
thread_local! {static WORKSPACE:RefCell<Workspace>=RefCell::default();}
impl Workspace {
    fn update_revision(&mut self, n: f64) {
        if n.is_finite() && n >= 0. && n.fract() == 0. {
            self.revision = n;
        }
    }
}

#[no_mangle]
pub extern "C" fn workspace_input(len: usize) -> *mut u8 {
    WORKSPACE.with_borrow_mut(|w| {
        w.input.resize(len, 0);
        w.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn workspace_loaded(revision: f64, groups_saved: bool) {
    WORKSPACE.with_borrow_mut(|w| {
        w.update_revision(revision);
        w.saved = groups_saved.then(|| mem::take(&mut w.input));
        w.pending = None;
        w.failures = 0;
    })
}
#[no_mangle]
pub extern "C" fn workspace_save_delay() -> u32 {
    WORKSPACE.with_borrow(|w| {
        let expected = w.pending.as_ref().or(w.saved.as_ref());
        if expected == Some(&w.input) {
            0
        } else {
            700
        }
    })
}
#[no_mangle]
pub extern "C" fn workspace_begin() -> f64 {
    WORKSPACE.with_borrow_mut(|w| {
        if w.pending.is_some() || w.saved.as_ref() == Some(&w.input) {
            return -1.;
        }
        w.pending = Some(mem::take(&mut w.input));
        w.revision
    })
}
#[no_mangle]
pub extern "C" fn workspace_commit(revision: f64, remote: bool) {
    WORKSPACE.with_borrow_mut(|w| {
        let Some(payload) = w.pending.take() else {
            return;
        };
        w.saved = Some(if remote {
            mem::take(&mut w.input)
        } else {
            payload
        });
        w.update_revision(revision);
        w.failures = 0;
    })
}
#[no_mangle]
pub extern "C" fn workspace_failed() -> u32 {
    WORKSPACE.with_borrow_mut(|w| {
        if w.pending.take().is_none() {
            return 0;
        }
        // A lost reply does not prove that the server rolled back.
        w.saved = None;
        w.failures = w.failures.saturating_add(1);
        match w.failures {
            1..=5 => (1000u32 << w.failures).min(30000),
            _ => 0,
        }
    })
}
#[no_mangle]
pub extern "C" fn workspace_retry() {
    WORKSPACE.with_borrow_mut(|w| {
        w.failures = 0;
        w.saved = None;
    })
}
#[no_mangle]
pub extern "C" fn workspace_poll(hidden: bool, dragging: bool) -> f64 {
    WORKSPACE.with_borrow(|w| {
        if hidden || dragging || w.pending.is_some() || w.saved.as_ref() != Some(&w.input) {
            -1.
        } else {
            w.revision
        }
    })
}
#[no_mangle]
pub extern "C" fn workspace_receive(revision: f64) -> bool {
    WORKSPACE.with_borrow_mut(|w| {
        if w.pending.is_some()
            || w.saved.is_none()
            || !revision.is_finite()
            || revision.fract() != 0.
            || revision <= w.revision
        {
            return false;
        }
        w.revision = revision;
        w.saved = Some(mem::take(&mut w.input));
        true
    })
}

fn valid_symbol(code: &str) -> bool {
    if let Some(us) = code.strip_prefix("US.") {
        return (1..=12).contains(&us.len())
            && us
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.');
    }
    let Some(cn) = code
        .strip_prefix("SH.")
        .or_else(|| code.strip_prefix("SZ."))
    else {
        return false;
    };
    if let Some(board) = cn.strip_prefix("BK").or_else(|| cn.strip_prefix("LIST")) {
        return (1..=10).contains(&board.len()) && board.bytes().all(|b| b.is_ascii_digit());
    }
    cn.len() == 6 && cn.bytes().all(|b| b.is_ascii_digit())
}
fn mode(symbol: &str, period: &str, requested: &str) -> &'static str {
    if symbol.starts_with("US.") && !long_period(period) {
        match requested {
            "extended" => "extended",
            "all" => "all",
            _ => "regular",
        }
    } else {
        "regular"
    }
}
fn entry(d: &Value) -> Value {
    let symbol = string(&d["symbol"]);
    let period = d["period"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("1d");
    let link = if valid_symbol(symbol) && items(&d["periods"]).iter().any(|p| p == period) {
        json!({"symbol":symbol,"period":period,"mode":mode(symbol,period,string(&d["mode"])),"analysis":d["analysis"]=="1"})
    } else {
        Value::Null
    };
    let view = match string(&d["view"]) {
        v @ ("review" | "api" | "scanner" | "desk" | "paper") => v,
        _ => "chart",
    };
    let settings = match string(&d["settings"]) {
        "agents" | "plans" => Some("agents"),
        k @ ("notifications" | "connection" | "cache" | "indicators" | "appearance") => Some(k),
        _ => None,
    };
    json!({"view":view,"settings":settings,"strategies":d["strategy"]=="1","link":link,
        "dock":d["secure"]==true&&!d["symbol"].is_null()&&!d["intent"].is_null(),
        "product":if d["intent"]=="options"{"options"}else{"stocks"},
        "symbol":if symbol.is_empty(){"US.SNDK"}else{symbol}})
}

pub(super) fn duplicate(d: &Value) -> bool {
    let title = |v: &Value| v.as_str().map(|s| s.trim().to_lowercase());
    items(&d["rows"]).iter().any(|r| {
        r["name"] == d["name"]
            && (!matches!(string(&d["name"]), "CUSTOM" | "PYTHON")
                || title(&r["title"]) == title(&d["title"]))
    })
}

fn indicators(d: &Value) -> Value {
    let mut seen = HashSet::new();
    let mut keep = Vec::new();
    let old = ["1m", "5m", "15m", "30m", "60m", "1d", "1w", "1mo"];
    for (i, source) in items(&d["rows"]).iter().enumerate() {
        let mut row = source.clone();
        let periods = items(&row["periods"]);
        let expand = d["periods"].is_array()
            && matches!(periods.len(), 6 | 8)
            && old[..periods.len()]
                .iter()
                .all(|p| periods.iter().any(|v| v == *p));
        if expand {
            row["periods"] = d["periods"].clone();
        }
        // Host supplies parsed parameters and the effective pane. serde_json's
        // sorted object keys canonicalize nested settings without mutating rows.
        if seen.insert(row.to_string()) {
            keep.push((i, expand));
        }
    }
    json!(keep)
}
fn append(d: &Value) -> Value {
    let mut result = json!({});
    for key in ["horizontal", "trends", "fibos"] {
        let existing = items(&d["current"][key]);
        let mut seen: HashSet<_> = existing.iter().map(string).collect();
        let positions = items(&d["batch"][key])
            .iter()
            .enumerate()
            .filter_map(|(i, v)| seen.insert(string(v)).then_some(i))
            .collect::<Vec<_>>();
        if positions.len() + existing.len() > 100 {
            return Value::Null;
        }
        result[key] = json!(positions);
    }
    result
}

#[no_mangle]
pub extern "C" fn workspace_view() -> *const u8 {
    WORKSPACE.with_borrow_mut(|w|{
        let d:Value=serde_json::from_slice(&w.input).unwrap_or_default();
        let result=match string(&d["event"]){
            "entry"=>entry(&d),
            "paper"=>crate::paper::view(&d),
            "defaults"=>crate::workspace_defaults::market(d["market"]=="US"),
            "quote_symbols"=>crate::workspace_quotes::symbols(&d),
            "quote_requests"=>crate::workspace_quotes::requests(&d),
            "quote_snapshots"=>crate::workspace_quotes::snapshots(&d),
            "quote_names"=>crate::workspace_quotes::names(&d),
            "indicator_rules"=>crate::indicator_rules::view(&d),
            "market_v2"=>crate::market_v2::view(&d),
            "drawing_groups"=>crate::drawing_groups::view(&d),
            "drawing_records"=>crate::drawing_records::view(&d),
            "scanner_editor"=>crate::scanner_editor::view(&d),
            "drawing_edits"=>crate::drawing_edits::view(&d),
            "plan_inheritance"=>crate::plan_inheritance::view(&d),
            "plan_candidates"=>crate::plan_candidates::view(&d),
            "strategy_editor"=>crate::strategy_editor::view(&d),
            "templates"=>crate::workspace_templates::view(&d),
            "navigation"=>crate::workspace_navigation::view(&d),
            "tiles"=>crate::workspace_tiles::view(&d),
            "capital_control"=>crate::capital_controls::view(&d),
            "indicator_control"=>crate::indicator_controls::view(&d),
            "duplicate"=>json!(duplicate(&d)),
            "indicators"=>indicators(&d),
            "append"=>append(&d),
            "market"=>json!({"layout":crate::workspace_tiles::layout_size(&d["layout"]),
                "mode":if d["market"]=="CN"{"regular"}else{match string(&d["mode"]){m@("regular"|"extended")=>m,_=>"all"}}}),
            "mode"=>json!(mode(string(&d["symbol"]),string(&d["period"]),string(&d["mode"]))),
            _=>Value::Null
        };
        w.output.clear();
        serde_json::to_writer(&mut w.output,&result).unwrap();
        w.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn workspace_size() -> usize {
    WORKSPACE.with_borrow(|w| w.output.len())
}
