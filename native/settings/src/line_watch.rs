//! A saved watch follows one drawing in its source bucket. The workspace write
//! and the new plan version (or tombstone) commit together.
use rusqlite::{params_from_iter, Result, Transaction};
use serde_json::{json, Value};

pub fn operand(
    workspace: &Value,
    symbol: &str,
    period: &str,
    id: &str,
    trend: bool,
) -> Option<Value> {
    let market = if symbol.starts_with("US.") {
        "US"
    } else {
        "CN"
    };
    let bucket = if trend { "trends" } else { "drawings" };
    let rows = workspace["markets"][market][bucket][format!("{symbol}:{period}")].as_array()?;
    let mut matches = rows.iter().filter(|r| r["id"] == id);
    let row = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let price = |p: &Value| p["price"].as_f64().filter(|v| *v > 0. && v.is_finite());
    if !trend {
        return Some(json!({"name":"NUMBER","value":price(row)?}));
    }
    let [mut a, mut b] = [&row["points"][0], &row["points"][1]];
    if a["time"].as_f64()? > b["time"].as_f64()? {
        std::mem::swap(&mut a, &mut b);
    }
    let (t1, t2) = (a["time"].as_f64()?, b["time"].as_f64()?);
    if !(t1 > 0. && t2 > t1) {
        return None;
    }
    Some(
        json!({"name":"TREND","line":"main","params":{"time1":t1,"price1":price(a)?,"time2":t2,"price2":price(b)?}}),
    )
}
pub const WATCHES: &str =
    "SELECT id,payload FROM scan_monitors WHERE json_extract(payload,'$.drawing_id') IS NOT NULL";
pub fn sync(tx: &Transaction<'_>, payload: &str) -> Result<()> {
    let exists = |name: &str| {
        tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
            [name],
            |r| r.get::<_, bool>(0),
        )
    };
    if !exists("scan_monitors")? {
        return Ok(());
    }
    let mut stmt = tx.prepare(WATCHES)?;
    let watches = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>>>()?;
    let edits = changes(payload, watches, exists("notification_outbox")?)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    for (sql, args) in edits {
        tx.execute(sql, params_from_iter(args))?;
    }
    Ok(())
}

// Both the native and DB-API paths execute this batch inside the workspace transaction.
// SQLite column affinity restores numeric types for version and updated.
type Statement = (&'static str, Vec<String>);
pub fn changes(
    payload: &str,
    watches: Vec<(String, String)>,
    outbox: bool,
) -> serde_json::Result<Vec<Statement>> {
    let mut edits = Vec::new();
    if watches.is_empty() {
        return Ok(edits);
    }
    let workspace = serde_json::from_str::<Value>(payload)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    for (id, raw) in watches {
        let mut m = serde_json::from_str::<Value>(&raw)?;
        let plan = &m["plan"];
        let right = &plan["rules"][0]["right"];
        let Some(key) = m["drawing_id"].as_str() else {
            continue;
        };
        let Some(symbol) = plan["scope"]["symbols"][0].as_str() else {
            continue;
        };
        let Some(period) = plan["periods"][0].as_str() else {
            continue;
        };
        let updated = operand(&workspace, symbol, period, key, right["name"] == "TREND");
        if let Some(ref v) = updated {
            let field = if v["name"] == "TREND" {
                "params"
            } else {
                "value"
            };
            if right[field] == v[field] {
                continue;
            }
        }
        edits.push((
            "DELETE FROM scan_checkpoints WHERE monitor_id=?",
            vec![id.clone()],
        ));
        if outbox {
            edits.push(("UPDATE notification_outbox SET status='cancelled',updated=? WHERE status IN ('pending','retry') AND (event_id=? OR event_id IN (SELECT event_id FROM scan_events WHERE monitor_id=?))",vec![now.to_string(),format!("started:{id}"),id.clone()]));
        }
        if let Some(v) = updated {
            let version = m["plan_version"].as_u64().unwrap_or(0) + 1;
            let right = &mut m["plan"]["rules"][0]["right"];
            if v["name"] == "TREND" {
                right["params"] = v["params"].clone()
            } else {
                right["value"] = v["value"].clone()
            }
            m["plan"]["version"] = json!(version);
            m["plan"]["updated"] = json!(now);
            m["plan_version"] = json!(version);
            m["activated_at"] = json!(now);
            m["updated"] = json!(now);
            m["next_run"] = json!(0);
            edits.push((
                "UPDATE scan_plans SET payload=?,version=?,updated=? WHERE id=?",
                vec![
                    m["plan"].to_string(),
                    version.to_string(),
                    now.to_string(),
                    m["plan_id"].as_str().unwrap_or_default().into(),
                ],
            ));
            edits.push((
                "UPDATE scan_monitors SET payload=?,updated=? WHERE id=?",
                vec![m.to_string(), now.to_string(), id],
            ));
        } else {
            edits.push((
                "INSERT OR IGNORE INTO scan_deleted_monitors VALUES(?)",
                vec![id.clone()],
            ));
            edits.push(("DELETE FROM scan_monitors WHERE id=?", vec![id.clone()]));
            edits.push((
                "DELETE FROM monitor_push_routes WHERE monitor_id=?",
                vec![id],
            ));
        }
    }
    Ok(edits)
}
