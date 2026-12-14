//! Per-symbol drawing collections. Never rewrite user geometry or the IDs used by period linking.
use crate::scan_panel::{items, string};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
fn identity(row: &Value) -> (String, String) {
    let kind = string(&row["kind"]);
    let id = string(&row["id"]);
    let period = string(&row["period"]);
    let (scope, raw) = if let Some(rest) = id.strip_prefix("grp.").and_then(|v| v.split_once('.')) {
        (format!("grp.{}", rest.0), rest.1)
    } else {
        (period.to_owned(), id)
    };
    // Editing a text label only changes the encoded note, not its underlying ID.
    let base = raw
        .strip_prefix("note-")
        .and_then(|x| x.split_once('.'))
        .map_or(raw, |(_, id)| id);
    (format!("{kind}:{scope}:{base}"), format!("{kind}:{base}"))
}
pub(super) fn view(d: &Value) -> Value {
    let rows = items(&d["rows"]);
    let keys: Vec<_> = rows.iter().map(identity).collect();
    let active: HashSet<_> = keys.iter().map(|(k, _)| k.clone()).collect();
    let mut folders = Vec::new();
    let mut owners = HashMap::new();
    let mut seen = HashSet::new();
    let op = string(&d["op"]);
    let target = string(&d["target"]);
    let mut remove = Vec::new();
    let mut transfers = HashMap::new();
    if op == "sync" {
        let old: HashMap<_, _> = items(&d["before"]).iter().map(identity).collect();
        let mut changes: HashMap<&String, HashSet<&String>> = HashMap::new();
        for (k, b) in &keys {
            if !old.contains_key(k) {
                changes.entry(b).or_default().insert(k);
            }
        }
        for (k, b) in &old {
            if !active.contains(k) {
                if let Some(set) = changes.get(b).filter(|s| s.len() == 1) {
                    transfers.insert(k.clone(), *set.iter().next().unwrap());
                }
            }
        }
    }
    let move_key = string(&d["key"]);
    let input = items(&d["folders"]);
    let valid_move = op == "move"
        && active.contains(move_key)
        && (target.is_empty() || input.iter().any(|g| g["id"] == target));
    for g in input {
        let id = string(&g["id"]);
        if id.is_empty() || !seen.insert(id) {
            continue;
        }
        for key in items(&g["keys"]).iter().filter_map(Value::as_str) {
            let k = transfers.get(key).map_or(key, |v| v.as_str());
            if active.contains(k) {
                owners.entry(k.to_owned()).or_insert(id);
            }
        }
        if id == target && matches!(op, "delete" | "dissolve") {
            continue;
        }
        let name = if op == "rename" && id == target {
            string(&d["name"]).trim()
        } else {
            string(&g["name"])
        };
        folders.push(json!({"id":id,"name":name,"keys":[]}));
    }
    if valid_move {
        if target.is_empty() {
            owners.remove(move_key);
        } else {
            owners.insert(move_key.to_owned(), target);
        }
    }
    if op == "create"
        && !target.is_empty()
        && !seen.contains(target)
        && !string(&d["name"]).trim().is_empty()
    {
        folders.insert(0, json!({"id":target,"name":d["name"],"keys":[]}));
        if let Some(prefix) = d["run"].as_str().filter(|p| !p.is_empty()) {
            for (k, base) in &keys {
                if base
                    .split_once(':')
                    .is_some_and(|(_, v)| v.starts_with(prefix))
                {
                    owners.insert(k.clone(), target);
                }
            }
        }
    }
    let pos: HashMap<_, _> = folders
        .iter()
        .enumerate()
        .map(|(i, g)| (string(&g["id"]).to_owned(), i))
        .collect();
    let mut summaries = vec![json!({"periods":[]}); folders.len()];
    let mut counted = HashSet::new();
    let mut members = Vec::new();
    for (i, ((key, _), r)) in keys.iter().zip(rows).enumerate() {
        let id = owners.get(key).copied().unwrap_or("");
        if op == "delete" && !target.is_empty() && id == target {
            remove.push(i);
        }
        members.push(json!([key, id]));
        let Some(&j) = pos.get(id) else { continue };
        if counted.insert(key) {
            folders[j]["keys"].as_array_mut().unwrap().push(json!(key));
        }
        let info = &mut summaries[j];
        let periods = info["periods"].as_array_mut().unwrap();
        if !periods.contains(&r["period"]) {
            periods.push(r["period"].clone());
        }
        if r["all"] == true {
            info["all"] = json!(true);
        }
        for t in items(&r["times"]).iter().filter_map(Value::as_i64) {
            if info["start"].as_i64().is_none_or(|x| t < x) {
                info["start"] = json!(t);
            }
            if info["end"].as_i64().is_none_or(|x| t > x) {
                info["end"] = json!(t);
            }
        }
    }
    json!({"folders":folders,"members":members,"summaries":summaries,"remove":remove})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linked_copies_and_independent_batches() {
        let mut d = json!({"op":"create","target":"a","name":"first","run":"run1.","rows":[
   {"kind":"trend","period":"5m","id":"grp.link.run1.x","times":[1,4]},
   {"kind":"trend","period":"1d","id":"grp.link.run1.x","times":[1,4]},
   {"kind":"trend","period":"1d","id":"run2.x"},{"kind":"trend","period":"1d","id":"manual"}]});
        let a = view(&d);
        assert_eq!(a["folders"][0]["keys"].as_array().unwrap().len(), 1);
        d["folders"] = a["folders"].clone();
        d["op"] = json!("delete");
        assert_eq!(view(&d)["remove"], json!([0, 1]));
        d["op"] = json!("dissolve");
        assert_eq!(view(&d)["remove"], json!([]));
        d["op"] = json!("move");
        d["key"] = a["members"][3][0].clone();
        d["folders"] = view(&d)["folders"].clone();
        d["target"] = json!("");
        d["folders"] = view(&d)["folders"].clone();
        d["op"] = json!("delete");
        d["target"] = json!("a");
        assert_eq!(view(&d)["remove"], json!([0, 1]));
    }
}
