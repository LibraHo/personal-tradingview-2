//! The embedded API uses the same channel edits as the HTTPS gateway. Keep the
//! caller's connection, including transaction rollback on an invalid edit.
use crate::{notification_embedded::eligible, notification_worker::notification_enqueue};
use nas_market_storage::notification_profile as sql;
use pyo3::{
    exceptions::{PyKeyError, PyValueError},
    prelude::*,
    types::{PyDict, PyList},
};

type Obj<'py> = Bound<'py, PyAny>;
fn now(host: &Obj<'_>) -> PyResult<f64> {
    host.getattr("time")?.call_method0("time")?.extract()
}
fn uid(host: &Obj<'_>) -> PyResult<String> {
    host.getattr("uuid")?
        .call_method0("uuid4")?
        .getattr("hex")?
        .extract()
}

#[pyfunction(signature=(host,db,body,ident=None))]
pub fn notification_profile_save<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    body: &Bound<'py, PyDict>,
    ident: Option<&str>,
) -> PyResult<Obj<'py>> {
    let json = host.getattr("json")?;
    // Existing callers use a previously returned public channel as the edit base.
    let fields = body.copy()?;
    for key in ["id", "has_url", "has_headers"] {
        if fields.contains(key)? {
            fields.del_item(key)?;
        }
    }
    let raw: String = json.call_method1("dumps", (fields,))?.extract()?;
    let input = sql::parse(raw.as_bytes()).ok_or_else(|| PyValueError::new_err(sql::INVALID))?;
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    let (id, old, cursor) = match ident.filter(|s| !s.is_empty()) {
        Some(id) => {
            let row = db
                .call_method1("execute", (sql::FETCH, (id,)))?
                .call_method0("fetchone")?;
            if row.is_none() {
                return Err(PyKeyError::new_err(id.to_owned()));
            }
            let old: (String, String) = (row.get_item(0)?.extract()?, row.get_item(1)?.extract()?);
            (id.to_owned(), Some(old), row.get_item(2)?.extract::<i64>()?)
        }
        None => (uid(host)?, None, 0),
    };
    let edit = sql::prepare(
        input,
        &id,
        old.as_ref()
            .map(|(secret, payload)| (secret.as_str(), payload.as_str())),
        nas_market_trading::destination::validate_webhook,
    )
    .map_err(PyValueError::new_err)?;
    if let Some(ids) = &edit.check_monitors {
        if db
            .call_method1("execute", (sql::MISSING, (ids,)))?
            .call_method0("fetchone")?
            .get_item(0)?
            .is_truthy()?
        {
            return Err(PyValueError::new_err(sql::UNAVAILABLE));
        }
    }
    let latest: i64 = db
        .call_method1("execute", (sql::LATEST,))?
        .call_method0("fetchone")?
        .get_item(0)?
        .extract()?;
    let encode = |raw: &str| json.call_method1("dumps", (json.call_method1("loads", (raw,))?,));
    let payload = encode(&edit.payload)?;
    let credentials = encode(&edit.credentials)?;
    if let Some((_, old_payload)) = old {
        if edit.expanded {
            let channel = json.call_method1("loads", (old_payload,))?;
            for row in db
                .call_method1("execute", (sql::BACKLOG, (cursor, latest)))?
                .try_iter()?
            {
                let row = row?;
                let event = json.call_method1("loads", (row.get_item(1)?,))?;
                if eligible(&channel, &event, &row.get_item(2)?, &row.get_item(0)?)? {
                    let message = host.call_method1("format_event", (&event,))?;
                    host.getattr("Notifications")?
                        .call_method1("enqueue", (db, &id, event.get_item("event_id")?, message))?;
                }
            }
        }
        db.call_method1(
            "execute",
            (
                sql::UPDATE,
                (
                    payload,
                    credentials,
                    if edit.changed { latest } else { cursor },
                    &id,
                ),
            ),
        )?;
        if edit.cancel_pending() {
            db.call_method1("execute", (sql::CANCEL, (now(host)?, &id)))?;
        }
    } else {
        db.call_method1(
            "execute",
            (sql::INSERT, (&id, payload, credentials, latest)),
        )?;
    }
    json.call_method1("loads", (edit.response,))
}

#[pyfunction]
pub fn notification_profile_delete(host: &Obj<'_>, db: &Obj<'_>, id: &str) -> PyResult<()> {
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    if !db
        .call_method1("execute", (sql::DELETE, (id,)))?
        .getattr("rowcount")?
        .is_truthy()?
    {
        return Err(PyKeyError::new_err(id.to_owned()));
    }
    db.call_method1("execute", (sql::CANCEL, (now(host)?, id)))?;
    Ok(())
}

#[pyfunction]
pub fn notification_profile_test<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    id: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    if !db
        .call_method1("execute", (sql::EXISTS, (id,)))?
        .call_method0("fetchone")?
        .get_item(0)?
        .is_truthy()?
    {
        return Err(PyKeyError::new_err(id.extract::<String>()?));
    }
    if db
        .call_method1(
            "execute",
            (sql::RECENT_TEST, (id, now(host)? - sql::TEST_DELAY)),
        )?
        .call_method0("fetchone")?
        .get_item(0)?
        .is_truthy()?
    {
        return Err(PyValueError::new_err(sql::TEST_WAIT));
    }
    let event = format!("test:{}", uid(host)?)
        .into_pyobject(host.py())?
        .into_any();
    let message = host
        .getattr("json")?
        .call_method1("loads", (sql::TEST_MESSAGE,))?;
    notification_enqueue(host, db, id, &event, &message)
}

#[pyfunction]
pub fn notification_public<'py>(row: &Obj<'py>) -> PyResult<Obj<'py>> {
    let loads = row.py().import("json")?.getattr("loads")?;
    let secret = loads.call1((row.get_item("secret")?,))?;
    let payload = loads.call1((row.get_item("payload")?,))?;
    payload.call_method1("pop", ("routing_revision", row.py().None()))?;
    for (key, flag) in [("url", "has_url"), ("headers", "has_headers")] {
        payload.set_item(flag, secret.get_item(key)?.is_truthy()?)?;
    }
    Ok(payload)
}

#[pyfunction]
pub fn notification_list<'py>(db: &Obj<'py>, kind: &str) -> PyResult<Bound<'py, PyList>> {
    let py = db.py();
    let rows = PyList::empty(py);
    let query = match kind {
        "channels" | "profiles" => {
            "SELECT payload,secret FROM notification_channels ORDER BY rowid"
        }
        "monitors" => "SELECT payload FROM scan_monitors",
        "records" => sql::RECORDS,
        "choices" => {
            for source in crate::notification_bindings::notification_channel_configs(db)?.iter() {
                let item = PyDict::new(py);
                for key in ["id", "name", "enabled"] {
                    item.set_item(key, source.get_item(key)?)?;
                }
                rows.append(item)?;
            }
            return Ok(rows);
        }
        _ => return Err(PyValueError::new_err("unknown notification view")),
    };
    let loads = py.import("json")?.getattr("loads")?;
    for row in db.call_method1("execute", (query,))?.try_iter()? {
        let row = row?;
        match kind {
            "channels" | "profiles" => {
                let public = notification_public(&row)?;
                if kind == "profiles" {
                    for key in ["monitor_ids", "all_monitors", "confirmation"] {
                        public.call_method1("pop", (key, py.None()))?;
                    }
                }
                rows.append(public)?;
            }
            "monitors" => {
                let source = loads.call1((row.get_item(0)?,))?;
                let item = PyDict::new(py);
                for key in ["id", "name", "enabled", "interval_seconds", "schedule"] {
                    item.set_item(key, source.call_method1("get", (key,))?)?;
                }
                rows.append(item)?;
            }
            _ => rows.append(py.import("builtins")?.getattr("dict")?.call1((row,))?)?,
        }
    }
    Ok(rows)
}
