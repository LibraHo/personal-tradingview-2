//! Chart tiles and the selected watchlist share one snapshot request per symbol.
use crate::scan_panel::{items, string};
use indexmap::{IndexMap, IndexSet};
use serde_json::{json, Value};

pub(super) fn symbols(d: &Value) -> Value {
    let visible = items(&d["tiles"])
        .iter()
        .take(d["layout"].as_u64().unwrap_or(1) as usize)
        .filter(|tile| tile["contract"] != true)
        .map(|tile| string(&tile["symbol"]));
    let ordered: IndexSet<_> = visible
        .chain(items(&d["symbols"]).iter().map(string))
        .filter(|s| !s.is_empty())
        .collect();
    json!(ordered.into_iter().collect::<Vec<_>>().join(","))
}

pub(super) fn requests(d: &Value) -> Value {
    let symbols = string(&d["symbols"])
        .split(',')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let batches = symbols
        .chunks(100)
        .map(|chunk| chunk.join(","))
        .collect::<Vec<_>>();
    json!({"batches":batches,"lookup":d["market"]=="CN","interval":20000})
}

// Return coordinates into the original HTTP responses so quotes retain every
// provider field, including fields not used by the current row renderer.
pub(super) fn snapshots(d: &Value) -> Value {
    let mut rows = IndexMap::new();
    let mut stale = false;
    for (i, batch) in items(&d["batches"]).iter().enumerate() {
        stale |= batch["stale"] == true;
        let Some(quotes) = batch["quotes"].as_array() else {
            return Value::Null;
        };
        for (j, q) in quotes.iter().enumerate() {
            let Some(symbol) = q["symbol"].as_str() else {
                return Value::Null;
            };
            rows.insert(symbol, (i, j));
        }
    }
    json!({"rows":rows.into_values().collect::<Vec<_>>(),"stale":stale})
}

pub(super) fn names(d: &Value) -> Value {
    let mut names = IndexMap::new();
    for symbol in items(&d["groups"]).iter().flat_map(items).map(string) {
        names.insert(symbol, symbol);
    }
    for pair in items(&d["quotes"]) {
        let name = string(&pair[1]);
        if !name.is_empty() {
            names.insert(string(&pair[0]), name);
        }
    }
    for pair in items(&d["names"]) {
        names.insert(string(&pair[0]), string(&pair[1]));
    }
    json!(names.into_iter().collect::<Vec<_>>())
}
