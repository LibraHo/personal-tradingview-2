//! Journal changes on a caller-owned SQLite transaction. Keep adapter-specific
//! values as Python objects, including large versions and historical text.
use crate::{ledger_records::review_update_references, settings::http_error};
use nas_market_storage::{review, review_write as write};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySet},
};

type Obj<'py> = Bound<'py, PyAny>;

fn check_revision(old: &Obj<'_>, revision: &Obj<'_>) -> PyResult<()> {
    let matches = if old.is_truthy()? {
        old.get_item("revision")?.eq(revision)?
    } else {
        revision.eq(0)?
    };
    if matches {
        Ok(())
    } else {
        Err(http_error(old.py(), 409, Some(write::REVISION)))
    }
}

fn rule<'py>(row: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(row.py());
    out.call_method1("update", (row,))?;
    out.set_item("active", row.get_item("active")?.is_truthy()?)?;
    Ok(out)
}

#[pyfunction]
#[pyo3(signature=(db,market,active=None))]
pub fn review_rules_db<'py>(
    db: &Obj<'py>,
    market: &str,
    active: Option<bool>,
) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(db.py());
    for row in db
        .call_method1("execute", (review::RULES, (market,)))?
        .try_iter()?
    {
        let row = row?;
        if active.is_none() || active == Some(row.get_item("active")?.is_truthy()?) {
            out.append(rule(&row)?)?;
        }
    }
    Ok(out)
}

#[pyfunction]
pub fn review_rule_db<'py>(
    db: &Obj<'py>,
    market: &str,
    id: &str,
    title: &str,
    created: f64,
    active: bool,
    revision: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = db.py();
    let adding = revision.eq(0)?;
    let rules = review_rules_db(db, market, None)?;
    let mut duplicate = false;
    let mut found = false;
    for row in rules.iter() {
        if !adding && row.get_item("id")?.eq(id)? {
            check_revision(&row, revision)?;
            found = true;
        } else if row.get_item("title")?.eq(title)? {
            duplicate = true;
        }
    }
    if !adding && !found {
        return Err(http_error(py, 404, Some("纪律不存在")));
    }
    if let Some((code, msg)) = review::rule_conflict(adding, duplicate, rules.len()) {
        return Err(http_error(py, code, Some(msg)));
    }
    if adding {
        db.call_method1(
            "execute",
            (review::INSERT_RULE, (id, market, title, created)),
        )?;
    } else {
        db.call_method1("execute", (review::UPDATE_RULE, (title, active, id)))?;
    }
    let saved = db
        .call_method1(
            "execute",
            (
                "SELECT * FROM review_rules WHERE id=? AND market=?",
                (id, market),
            ),
        )?
        .call_method0("fetchone")?;
    rule(&saved)
}

#[pyfunction]
pub fn review_merge_day<'py>(old: &Obj<'py>, patch: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let data = PyDict::new(old.py());
    if old.is_truthy()? {
        for field in ["revision", "traded", "symbols"]
            .into_iter()
            .chain(write::DAY_TEXT)
        {
            data.set_item(field, old.get_item(field)?)?;
        }
        let ids = PyList::empty(old.py());
        for item in old.get_item("violations")?.try_iter()? {
            ids.append(item?.get_item("id")?)?;
        }
        data.set_item("violations", ids)?;
    } else {
        data.set_item("traded", true)?;
    }
    data.call_method1("update", (patch,))?;
    Ok(data)
}

fn day<'py>(db: &Obj<'py>, market: &str, old: &Obj<'py>, data: &Obj<'py>) -> PyResult<()> {
    let py = db.py();
    let rules = PyDict::new(py);
    for row in review_rules_db(db, market, None)?.iter() {
        rules.set_item(row.get_item("id")?, row)?;
    }
    let snapshots = PyDict::new(py);
    if old.is_truthy()? {
        for row in old.get_item("violations")?.try_iter()? {
            let row = row?;
            snapshots.set_item(row.get_item("id")?, row)?;
        }
    }
    let violations = PyDict::new(py);
    for id in data.get_item("violations")?.try_iter()? {
        let id = id?;
        if violations.contains(&id)? {
            continue;
        }
        let Some(rule) = rules.get_item(&id)? else {
            return Err(http_error(py, 422, Some(write::BAD_RULE)));
        };
        if let Some(snapshot) = snapshots.get_item(&id)? {
            violations.set_item(&id, snapshot)?;
        } else if rule.get_item("active")?.is_truthy()? {
            let snapshot = PyDict::new(py);
            snapshot.set_item("id", &id)?;
            snapshot.set_item("title", rule.get_item("title")?)?;
            violations.set_item(&id, snapshot)?;
        } else {
            return Err(http_error(py, 422, Some(write::BAD_RULE)));
        }
    }
    data.set_item("violations", violations.values())?;
    let seen = PySet::empty(py)?;
    for item in data.get_item("symbols")?.try_iter()? {
        let item = item?;
        let code = item
            .get_item("symbol")?
            .call_method0("strip")?
            .call_method0("upper")?;
        if !review::symbol(&code.extract::<String>()?, market) {
            return Err(http_error(py, 422, Some(write::BAD_SYMBOL)));
        }
        if seen.contains(&code)? {
            return Err(http_error(py, 422, Some(write::DUPLICATE)));
        }
        seen.add(&code)?;
        item.set_item("symbol", code)?;
        item.set_item("name", item.get_item("name")?.call_method0("strip")?)?;
    }
    Ok(())
}

fn week<'py>(db: &Obj<'py>, market: &str, old: &Obj<'py>, data: &Obj<'py>) -> PyResult<()> {
    let id = data.get_item("focus_rule_id")?;
    if !id.is_truthy()? {
        return data.set_item("focus_title", "");
    }
    let row = db
        .call_method1("execute", (write::FOCUS_TITLE, (market, &id)))?
        .call_method0("fetchone")?;
    if row.is_none() {
        return Err(http_error(db.py(), 422, Some(write::BAD_FOCUS)));
    }
    let title = if old.is_truthy()? && old.get_item("focus_rule_id")?.eq(&id)? {
        old.get_item("focus_title")?
    } else {
        row.get_item(0)?
    };
    data.set_item("focus_title", title)
}

#[pyfunction]
pub fn review_entry_db<'py>(
    db: &Obj<'py>,
    market: &str,
    date: &str,
    weekly: bool,
    body: &Obj<'py>,
    merge: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = db.py();
    let json = py.import("json")?;
    let (table, key) = write::journal(weekly);
    let select = format!("SELECT value FROM {table} WHERE market=? AND {key}=?");
    let row = db
        .call_method1("execute", (select, (market, date)))?
        .call_method0("fetchone")?;
    let old = if row.is_none() {
        row
    } else {
        json.call_method1("loads", (row.get_item(0)?,))?
    };
    let revision = body.getattr("revision")?;
    check_revision(&old, &revision)?;
    let data = if merge.is_none() {
        body.clone()
    } else {
        merge.call1((&old, body))?
    }
    .call_method0("model_dump")?;
    let fields: &[&str] = if weekly {
        week(db, market, &old, &data)?;
        &write::WEEK_TEXT
    } else {
        day(db, market, &old, &data)?;
        &write::DAY_TEXT
    };
    data.set_item("market", market)?;
    data.set_item(key, date)?;
    data.set_item("revision", revision.add(1)?)?;
    data.set_item("updated", clock.call0()?)?;
    let texts = PyList::empty(py);
    for &key in fields {
        texts.append(data.get_item(key)?)?;
    }
    data.set_item(
        "references",
        review_update_references(db, market, key, date, texts.as_any())?,
    )?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("ensure_ascii", false)?;
    let value = json.call_method("dumps", (&data,), Some(&kwargs))?;
    let sql = format!("INSERT INTO {table} VALUES(?,?,?) ON CONFLICT(market,{key}) DO UPDATE SET value=excluded.value");
    db.call_method1("execute", (sql, (market, date, value)))?;
    Ok(data)
}
