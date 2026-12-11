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
            if !matches!(value.provider.as_str(), "local" | "server" | "openclaw")
                || value.url.chars().count() > 2000
                || value.agent.len() > 80
                || !value
                    .agent
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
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
                let row=tx.query_row(destination::PUBLIC,[],|r|Ok(Public{
                    provider:r.get(0)?,url:r.get(1)?,agent:r.get(2)?,has_token:r.get(3)?})).optional()?;
                let json = match row {
                    Some(value) => serde_json::to_string(&value).expect("public settings are JSON"),
                    None => r#"{"provider":"server","url":"","agent":"","has_token":false}"#.into(),
                };
                Reply { code: 200, json }
            }
            Some(value) => {
                let (url, token, agent): (String, String, String) = tx
                    .query_row(
                        destination::PREVIOUS,
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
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
