//! Platform-owned AI provider settings. The public read selects only token presence.
use crate::http_reply::Reply;
use hyper::Method;
use nas_market_trading::destination::{self, Gateway};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Duration};

pub enum Action {
    Read,
    Save,
}
impl Action {
    pub fn parse(method: &Method, path: &str) -> Option<Self> {
        if !matches!(path, "/api/trade/agent-settings" | "/api/trade/plan-agent") {
            return None;
        }
        match *method {
            Method::GET => Some(Self::Read),
            Method::PUT => Some(Self::Save),
            _ => None,
        }
    }
    pub fn run(self, path: &Path, bytes: &[u8]) -> rusqlite::Result<Option<Reply>> {
        let data = if matches!(self, Self::Save) {
            let Ok(mut value) = serde_json::from_slice::<Input>(bytes) else {
                return Ok(None);
            };
            value.url = value.url.trim().to_owned();
            value.agent = value.agent.trim().to_owned();
            value.token = value.token.map(|s| s.trim().to_owned());
            if destination::channel(&value.provider).is_none()
                || value.url.chars().count() > 2000
                || value.agent.len() > 80
                || value
                    .token
                    .as_ref()
                    .is_some_and(|v| v.chars().count() > 8192)
            {
                return Ok(Some(Reply::detail(422, "请求字段或格式不正确")));
            }
            Some(value)
        } else {
            None
        };
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(Duration::from_secs(10))?;
        nas_market_storage::ledger::ensure_schema(&mut db)?;
        let tx = db.transaction_with_behavior(if data.is_some() {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })?;
        let reply = match data {
            None => {
                #[derive(Serialize)]
                struct Public {
                    provider: String,
                    url: String,
                    agent: String,
                    has_token: i64,
                }
                let row = tx
                    .query_row(destination::PUBLIC, [], |r| {
                        Ok(Public {
                            provider: r.get(0)?,
                            url: r.get(1)?,
                            agent: r.get(2)?,
                            has_token: r.get(3)?,
                        })
                    })
                    .optional()?;
                let mut json = match row {
                    Some(value) => serde_json::to_string(&value).expect("public settings are JSON"),
                    None => r#"{"provider":"server","url":"","agent":"","has_token":false}"#.into(),
                };
                if tx.prepare(destination::EXISTS)?.exists([])? {
                    let mut profiles = serde_json::Map::new();
                    let mut stmt = tx.prepare(destination::CHANNELS)?;
                    let mut rows = stmt.query([])?;
                    while let Some(r) = rows.next()? {
                        profiles.insert(
                            r.get(0)?,
                            serde_json::json!({"url":r.get::<_,String>(1)?,
                            "agent":r.get::<_,String>(2)?,"has_token":r.get::<_,i64>(3)?}),
                        );
                    }
                    if profiles.keys().any(|id| destination::direct(id)) {
                        let mut data: serde_json::Value = serde_json::from_str(&json).unwrap();
                        data["profiles"] = profiles.into();
                        json = data.to_string();
                    }
                }
                Reply { code: 200, json }
            }
            Some(value) => {
                tx.execute(destination::INIT, [])?;
                tx.execute(destination::PRESERVE, [])?;
                let slot = destination::slot(&value.provider);
                let (url, token, agent): (String, String, String) = tx
                    .query_row(destination::PROFILE, [slot], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })
                    .optional()?
                    .unwrap_or_default();
                let saved = match (Gateway { url, token, agent }).update(
                    &value.provider,
                    &value.url,
                    value.token.as_deref().unwrap_or_default(),
                    &value.agent,
                ) {
                    Ok(saved) => saved,
                    Err(reason) => return Ok(Some(Reply::detail(422, reason))),
                };
                tx.execute(
                    destination::STORE,
                    params![slot, saved.url, saved.token, saved.agent],
                )?;
                tx.execute(
                    destination::SAVE,
                    params![value.provider, saved.url, saved.token, saved.agent],
                )?;
                Reply {
                    code: 200,
                    json: r#"{"saved":true}"#.into(),
                }
            }
        };
        tx.commit()?;
        Ok(Some(reply))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    provider: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    agent: String,
    token: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn provider_credentials_are_bound_to_the_saved_destination() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let save = |data: Value| {
            Action::Save
                .run(file.path(), &serde_json::to_vec(&data).unwrap())
                .unwrap()
                .unwrap()
                .code
        };
        let a = "https://operator.example.invalid/path";
        assert_eq!(
            save(json!({"provider":"openclaw","url":a,"token":"fixture","agent":"alpha"})),
            200
        );
        assert_eq!(save(json!({"provider":"local"})), 200);
        assert_eq!(
            save(
                json!({"provider":"openclaw","url":"https://new.example.invalid","agent":"other"})
            ),
            422
        );
        let state = Action::Read.run(file.path(), &[]).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&state.json).unwrap(),
            json!({"provider":"local","url":a,"has_token":1,"agent":"alpha"})
        );
        assert_eq!(
            save(json!({"provider":"openclaw","url":a,"agent":"beta"})),
            200
        );
        assert_eq!(
            save(json!({"provider":"openai","agent":"gpt-4.1-mini"})),
            422
        );
        assert_eq!(
            save(json!({"provider":"openai","agent":"gpt-4.1-mini","token":"first-key"})),
            200
        );
        assert_eq!(
            save(json!({"provider":"deepseek","agent":"deepseek-flash"})),
            422
        );
        assert_eq!(
            save(json!({"provider":"deepseek","agent":"deepseek-flash","token":"second-key"})),
            200
        );
        assert_eq!(
            save(json!({"provider":"openai","agent":"gpt-4.1-mini","url":"https://wrong.example"})),
            422
        );
        assert_eq!(
            save(json!({"provider":"openai","agent":"gpt-4.1-mini"})),
            200
        );
        let public = Action::Read.run(file.path(), &[]).unwrap().unwrap().json;
        assert!(
            public.contains("deepseek-flash")
                && !public.contains("-key")
                && !public.contains("fixture")
        );
        assert_eq!(
            save(json!({"provider":"openclaw","url":a,"agent":"beta"})),
            200
        );
        assert_eq!(
            save(
                json!({"provider":"compatible","url":"https://example.test/v1","agent":"group/name:free","token":"example"})
            ),
            200
        );
        assert_eq!(
            save(
                json!({"provider":"compatible","url":"https://new.test/v1","agent":"group/name:free"})
            ),
            422
        );
        assert_eq!(
            save(json!({"provider":"hermes","url":"http://hermes:8642/v1","agent":"hermes-agent"})),
            422
        );
        assert_eq!(
            save(json!({"provider":"openclaw","url":a,"agent":"beta"})),
            200
        );
        let db = Connection::open(file.path()).unwrap();
        let saved: (String, String) = db
            .query_row(
                "SELECT token,agent FROM plan_fill_settings WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(saved, ("fixture".into(), "beta".into()));
    }
}
