//! Configure an operator's notification destination in one SQLite transaction.
use crate::{
    http_reply::Reply,
    legacy_json::{self, Encoding},
};
use nas_market_storage::notification_profile::{self as profile, Input};
pub(super) use profile::parse;
use rusqlite::{params, Connection, OptionalExtension};

fn database_json(v: &str) -> Option<String> {
    let raw = serde_json::from_str(v).ok()?;
    let mut json = String::new();
    legacy_json::encode(raw, &mut json, 0, Encoding::Database)?;
    Some(json)
}

pub(super) fn save(
    db: &Connection,
    id: Option<&str>,
    input: Input,
    origin: &str,
) -> rusqlite::Result<Option<Reply>> {
    let previous = if let Some(id) = id {
        let record = db
            .query_row(profile::FETCH, [id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .optional()?;
        if record.is_none() {
            return Ok(Some(Reply::detail(404, "通知渠道不存在")));
        }
        record
    } else {
        None
    };
    let cursor = previous.as_ref().map_or(0, |v| v.2);
    let ident = match id {
        Some(id) => id.to_owned(),
        None => nas_market_trading::uuid_hex()
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
    };

    let edit = match profile::prepare(
        input,
        &ident,
        previous
            .as_ref()
            .map(|(secret, payload, _)| (secret.as_str(), payload.as_str())),
        nas_market_trading::destination::validate_webhook,
    ) {
        Ok(edit) => edit,
        Err(message) => return Ok(Some(Reply::detail(422, message))),
    };
    if let Some(ids) = &edit.check_monitors {
        if db.query_row(profile::MISSING, [ids], |r| r.get::<_, bool>(0))? {
            return Ok(Some(Reply::detail(422, profile::UNAVAILABLE)));
        }
    }
    let latest: i64 = db.query_row(profile::LATEST, [], |r| r.get(0))?;
    if edit.expanded && !crate::notification_backlog::enqueue(db, &ident, cursor, latest, origin)? {
        return Ok(None);
    }
    let (Some(payload), Some(credentials)) = (
        database_json(&edit.payload),
        database_json(&edit.credentials),
    ) else {
        return Ok(None);
    };
    let cancel = edit.cancel_pending();
    let Some(json) = legacy_json::stored(rusqlite::types::Value::Text(edit.response), true) else {
        return Ok(None);
    };
    if id.is_some() {
        db.execute(
            profile::UPDATE,
            params![
                payload,
                credentials,
                if edit.changed { latest } else { cursor },
                ident
            ],
        )?;
        if cancel {
            db.execute(profile::CANCEL, params![crate::trade_http::now(), ident])?;
        }
    } else {
        db.execute(
            profile::INSERT,
            params![ident, payload, credentials, latest],
        )?;
    }
    Ok(Some(Reply { code: 200, json }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification_routes::Action;

    #[test]
    fn native_channel_change_keeps_credentials_and_rolls_back_rejected_retarget() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE scan_events(cursor INTEGER); INSERT INTO scan_events VALUES(3)",
        )
        .unwrap();
        let reply=Action::Save(None).run(&path,br#"{"name":"a","url":"https://fixture.invalid","headers":{"X-Demo":"private-fixture"}}"#,"")
            .unwrap().unwrap();
        assert_eq!(reply.code, 200);
        assert!(!reply.json.contains("private-fixture"));
        let public: serde_json::Value = serde_json::from_str(&reply.json).unwrap();
        let id = public["id"].as_str().unwrap();
        let read = || {
            db.query_row(
                "SELECT secret,cursor FROM notification_channels WHERE id=?",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .unwrap()
        };
        let before = read();
        assert_eq!(before.1, 3);
        for (body, status) in [
            (br#"{"name":"b"}"#.as_slice(), 200),
            (
                br#"{"name":"b","url":"https://other.invalid"}"#.as_slice(),
                422,
            ),
        ] {
            assert_eq!(
                Action::Save(Some(id.into()))
                    .run(&path, body, "")
                    .unwrap()
                    .unwrap()
                    .code,
                status
            );
            assert_eq!(read(), before);
        }
    }
}
