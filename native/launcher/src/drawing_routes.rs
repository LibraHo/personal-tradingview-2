//! Scoped drawing HTTP operations share the browser's workspace and revision transaction.
use crate::drawing_value::{Object, Value};
use crate::drawing_workspace::{self as workspace, KINDS};
use crate::{http_reply::Reply, legacy_json::Encoding};
use hyper::Method;
use std::{env, io, path::Path};

const PERIODS: [&str; 10] = [
    "120m", "15m", "1d", "1m", "1mo", "1w", "240m", "30m", "5m", "60m",
];
const SCOPE: &str = "请指定有效股票及周期";
const KIND: &str = "不支持的画线类型";

pub fn token(database: &Path) -> io::Result<String> {
    let path = env::var_os("DRAWING_API_TOKEN_FILE")
        .map(Into::into)
        .unwrap_or_else(|| database.with_file_name("drawing-api-token.txt"));
    nas_market_trading::market_gateway::drawing_token(
        &env::var("DRAWING_API_TOKEN").unwrap_or_default(),
        &path,
    )
}

pub enum Route {
    Capabilities,
    List,
    Create,
    Change(String, bool),
    Visibility,
}
impl Route {
    pub fn parse(method: &Method, path: &str) -> Option<Self> {
        let path = path.strip_prefix("/api/drawings/")?;
        Some(match (method, path) {
            (&Method::GET, "capabilities") => Self::Capabilities,
            (&Method::GET, "objects") => Self::List,
            (&Method::POST, "objects") => Self::Create,
            (&Method::PUT, "visibility") => Self::Visibility,
            (&Method::PATCH | &Method::DELETE, path) => {
                let raw = path.strip_prefix("objects/")?;
                let id = percent_encoding::percent_decode_str(raw)
                    .decode_utf8()
                    .ok()?;
                if id.is_empty() || id.contains('/') {
                    return None;
                }
                Self::Change(id.into_owned(), method == Method::DELETE)
            }
            _ => return None,
        })
    }
    pub fn writes(&self) -> bool {
        !matches!(self, Self::Capabilities | Self::List)
    }
}

fn valid_symbol(s: &str) -> bool {
    nas_market_storage::scan_scope::radar_symbol(s, true)
        || s.strip_prefix("SH.")
            .or_else(|| s.strip_prefix("SZ."))
            .is_some_and(|code| {
                code.chars().count() == 6
                    && code
                        .chars()
                        .all(|c| crate::drawing_value::decimal_digit(c).is_some())
            })
}
fn scope(symbol: &str, period: &str) -> Result<(&'static str, String), Reply> {
    if !valid_symbol(symbol) || !PERIODS.contains(&period) {
        return Err(Reply::detail(422, SCOPE));
    }
    Ok((
        if symbol.starts_with("US.") {
            "US"
        } else {
            "CN"
        },
        format!("{symbol}:{period}"),
    ))
}
fn field(kind: &str) -> Result<&'static str, Reply> {
    KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, f)| *f)
        .ok_or_else(|| Reply::detail(422, KIND))
}
fn list(raw: &Value, revision: &str, symbol: Option<&str>, period: Option<&str>) -> Option<Reply> {
    let view = workspace::view(raw);
    let mut objects = Vec::new();
    let mut visibility = Object::new();
    for (market, values) in view.field("markets").map()? {
        for (kind, field) in KINDS {
            for (key, rows) in values.field(field).map()? {
                let (code, interval) = key.rsplit_once(':').unwrap_or(("", key));
                if symbol.is_some_and(|s| s != code) {
                    continue;
                }
                for row in rows.array()? {
                    if period.is_some_and(|p| p != interval)
                        && row.field("timeframeScope").text() != Some("all")
                    {
                        continue;
                    }
                    let mut item = row.map()?.clone();
                    for (k, v) in [("symbol", code), ("period", interval), ("kind", kind)] {
                        item.insert(k.into(), Value::string(v));
                    }
                    objects.push(Value::Object(item));
                }
            }
        }
        visibility.insert(market.clone(), values.field("drawingsHidden").clone());
    }
    let objects = workspace::encoded(&Value::List(objects), Encoding::SettingResponse)?;
    let visibility = workspace::encoded(&Value::Object(visibility), Encoding::SettingResponse)?;
    Some(Reply {
        code: 200,
        json: format!(r#"{{"revision":{revision},"objects":{objects},"visibility":{visibility}}}"#),
    })
}

enum Action {
    Create(Value),
    Change(Option<Object>, bool),
    Hide(bool),
}
struct Edit {
    market: &'static str,
    key: String,
    field: &'static str,
    kind: String,
    id: String,
    action: Action,
}
impl Edit {
    fn create(mut body: Object) -> Result<Self, Reply> {
        if body.keys().any(|k| {
            !matches!(
                k.as_str(),
                "symbol"
                    | "period"
                    | "kind"
                    | "id"
                    | "price"
                    | "points"
                    | "axis"
                    | "color"
                    | "lineWidth"
                    | "lineStyle"
                    | "visible"
                    | "extend"
                    | "levels"
                    | "levelColors"
                    | "timeframeScope"
            )
        }) {
            return Err(Reply::detail(422, "存在不支持的画线字段"));
        }
        let kind = body
            .shift_remove("kind")
            .and_then(|v| v.text().map(str::to_owned))
            .unwrap_or_default();
        let field = field(&kind)?;
        let (market, key) = scope(
            body.get("symbol").and_then(Value::text).unwrap_or(""),
            body.get("period").and_then(Value::text).unwrap_or(""),
        )?;
        body.shift_remove("symbol");
        body.shift_remove("period");
        let id = match body.get("id") {
            None => format!(
                "agent-{}",
                nas_market_trading::uuid_hex()
                    .map_err(|_| Reply::detail(500, "Internal Server Error"))?
            ),
            Some(v) => v
                .text()
                .filter(|s| workspace::valid_id(s))
                .ok_or_else(|| Reply::detail(422, "画线 id 格式不正确"))?
                .to_owned(),
        };
        let object = workspace::clean(&Value::Object(body), &kind, &id, true)
            .map_err(|msg| Reply::detail(422, msg))?;
        Ok(Self {
            market,
            key,
            field,
            kind,
            id,
            action: Action::Create(object),
        })
    }
    fn visibility(body: Object) -> Result<Self, Reply> {
        let invalid = || Reply::detail(422, "需要 symbol、period、hidden 布尔值");
        if body.len() != 3 || !body.contains_key("symbol") || !body.contains_key("period") {
            return Err(invalid());
        }
        let Some(Value::Bool(hidden)) = body.get("hidden") else {
            return Err(invalid());
        };
        let (market, key) = scope(
            body["symbol"].text().unwrap_or(""),
            body["period"].text().unwrap_or(""),
        )?;
        Ok(Self {
            market,
            key,
            field: "drawingsHidden",
            kind: String::new(),
            id: String::new(),
            action: Action::Hide(*hidden),
        })
    }
    fn apply(
        self,
        raw: Value,
        rev: String,
        expected: Option<&str>,
    ) -> Option<(Reply, Option<(String, String)>)> {
        if expected.is_some_and(|s| s.trim_matches('"') != rev) {
            return Some((Reply::detail(409, "画线已更新，请重新读取后重试"), None));
        }
        let mut merged = workspace::merge(&raw, &raw);
        let groups = merged
            .field_mut("markets")?
            .field_mut(self.market)?
            .field_mut(self.field)?
            .map_mut()?;
        let next = workspace::next_revision(&rev)?;
        let (code, json) = match self.action {
            Action::Hide(hidden) => {
                groups.insert(self.key, Value::Bool(hidden));
                (200, format!(r#"{{"hidden":{hidden},"revision":{next}}}"#))
            }
            action => {
                let rows = groups
                    .entry(self.key)
                    .or_insert_with(|| Value::List(Vec::new()));
                let Value::List(rows) = rows else { return None };
                let index = rows
                    .iter()
                    .position(|row| row.field("id").text() == Some(&self.id));
                match action {
                    Action::Create(obj) => {
                        let json = workspace::encoded(&obj, Encoding::SettingResponse)?;
                        if let Some(i) = index {
                            let reply = if obj.equal(&rows[i]) {
                                Reply {
                                    code: 200,
                                    json: format!(
                                        r#"{{"object":{json},"revision":{rev},"created":false}}"#
                                    ),
                                }
                            } else {
                                Reply::detail(409, "同名 id 已存在且内容不同，请使用修改接口")
                            };
                            return Some((reply, None));
                        }
                        if rows.len() >= 100 {
                            return Some((Reply::detail(409, "该类型画线已达上限"), None));
                        }
                        rows.push(obj);
                        (
                            201,
                            format!(r#"{{"object":{json},"revision":{next},"created":true}}"#),
                        )
                    }
                    Action::Change(body, delete) => {
                        let Some(i) = index else {
                            return Some((Reply::detail(404, "画线不存在"), None));
                        };
                        let obj = if delete {
                            rows.remove(i)
                        } else {
                            let Some(body) = body.filter(|b| !b.contains_key("id")) else {
                                return Some((
                                    Reply::detail(422, "修改内容不正确，不能更改 id"),
                                    None,
                                ));
                            };
                            let mut value = rows[i].map()?.clone();
                            value.extend(body);
                            let obj = match workspace::clean(
                                &Value::Object(value),
                                &self.kind,
                                &self.id,
                                true,
                            ) {
                                Ok(obj) => obj,
                                Err(msg) => return Some((Reply::detail(422, msg), None)),
                            };
                            rows[i] = obj.clone();
                            obj
                        };
                        let json = workspace::encoded(&obj, Encoding::SettingResponse)?;
                        (
                            200,
                            format!(r#"{{"object":{json},"revision":{next},"deleted":{delete}}}"#),
                        )
                    }
                    Action::Hide(_) => unreachable!(),
                }
            }
        };
        let payload = workspace::encoded(&merged, Encoding::Workspace)?;
        if payload.len() > 1024 * 1024 {
            return Some((Reply::detail(413, "工作区设置过大"), None));
        }
        Some((Reply { code, json }, Some((payload, next))))
    }
}

impl Route {
    pub fn handle(
        self,
        database: &Path,
        query: &str,
        expected: Option<&str>,
        body: &[u8],
    ) -> Option<Result<Reply, rusqlite::Error>> {
        let query: indexmap::IndexMap<_, _> = form_urlencoded::parse(query.as_bytes()).collect();
        let param = |k: &str| query.get(k).map(|v| v.as_ref());
        if matches!(self, Self::Capabilities) {
            return Some(Ok(Reply{code:200,json:r#"{"version":1,"kinds":["horizontal","trend","fib","measure"],"periods":["120m","15m","1d","1m","1mo","1w","240m","30m","5m","60m"],"timeframe_scopes":["current","all"],"time_unit":"unix_seconds","trade_access":false,"limits":{"objects_per_kind_and_chart":100,"fib_levels":32},"auth":"Bearer drawing token"}"#.into()}));
        }
        if matches!(self, Self::List) {
            let (symbol, period) = (param("symbol"), param("period"));
            if symbol.is_some_and(|s| !valid_symbol(s))
                || period.is_some_and(|p| !PERIODS.contains(&p))
            {
                return Some(Ok(Reply::detail(422, "股票或周期无效")));
            }
            return nas_market_settings::workspace(database, false, |cell, rev| {
                let raw = workspace::decode(cell).ok_or(())?;
                let revision = crate::public_settings::revision(rev).ok_or(())?;
                Ok::<_, ()>((list(&raw, &revision, symbol, period).ok_or(())?, None))
            })
            .map(|r| r.ok())
            .transpose();
        }
        // Schema errors use FastAPI's validation response before acquiring the SQLite writer.
        let body = if body.is_empty() || body == b"null" {
            None
        } else {
            let Value::Object(o) = Value::parse(serde_json::from_slice(body).ok()?)? else {
                return None;
            };
            Some(o)
        };
        let edit = match self {
            Self::Create => Edit::create(body?),
            Self::Visibility => Edit::visibility(body?),
            Self::Change(id, delete) => {
                let (symbol, period, kind) = (param("symbol")?, param("period")?, param("kind")?);
                scope(symbol, period).and_then(|(market, key)| {
                    Ok(Edit {
                        market,
                        key,
                        field: field(kind)?,
                        kind: kind.into(),
                        id,
                        action: Action::Change(body, delete),
                    })
                })
            }
            _ => unreachable!(),
        };
        let edit = match edit {
            Ok(edit) => edit,
            Err(reply) => return Some(Ok(reply)),
        };
        nas_market_settings::workspace(database, true, |cell, rev| {
            let raw = workspace::decode(cell).ok_or(())?;
            let revision = crate::public_settings::revision(rev).ok_or(())?;
            edit.apply(raw, revision, expected).ok_or(())
        })
        .map(|r| r.ok())
        .transpose()
    }
}

impl Route {
    pub async fn serve(
        self,
        database: &Path,
        req: &mut hyper::Request<crate::chart_http::Body>,
    ) -> Option<hyper::Response<crate::chart_http::Body>> {
        use crate::chart_http::{full, response, small_json};
        use http_body_util::BodyExt;
        let reject = |code, msg| {
            let reply = Reply::detail(code, msg);
            response(
                hyper::StatusCode::from_u16(code).unwrap(),
                "application/json",
                reply.json,
            )
        };
        let credential = req
            .headers()
            .get("authorization")
            .map_or(Some(""), |v| v.to_str().ok())?
            .to_owned();
        let db = database.to_owned();
        let allowed = tokio::task::spawn_blocking(move || -> io::Result<Option<bool>> {
            let secret = token(&db)?;
            if !secret.is_ascii() {
                return Ok(None);
            }
            Ok(Some(nas_market_trading::market_gateway::bearer_matches(
                &credential,
                &secret,
            )))
        })
        .await;
        match allowed {
            Ok(Ok(Some(true))) => {}
            Ok(Ok(Some(false))) => return Some(reject(401, "需要有效的画线 API Token")),
            Ok(Ok(None)) => return None,
            _ => return Some(crate::trade_http::internal_error()),
        }
        if let Some(length) = req.headers().get("content-length") {
            if length.to_str().ok()?.parse::<u64>().ok()? > 32768 {
                return Some(reject(413, "请求过大"));
            }
        }
        let expected = req
            .headers()
            .get("if-match")
            .map(|s| s.to_str().map(str::to_owned))
            .transpose()
            .ok()?;
        let query = req.uri().query().unwrap_or("").to_owned();
        let mut bytes = bytes::Bytes::new();
        if self.writes() {
            if !small_json(req) {
                return None;
            }
            let body = std::mem::replace(req.body_mut(), full(""));
            let Ok(body) = body.collect().await else {
                return Some(reject(400, "There was an error parsing the body"));
            };
            bytes = body.to_bytes();
            *req.body_mut() = full(bytes.clone());
        }
        let db = database.to_owned();
        match tokio::task::spawn_blocking(move || {
            self.handle(&db, &query, expected.as_deref(), &bytes)
        })
        .await
        {
            Ok(Some(Ok(reply))) => Some(response(
                hyper::StatusCode::from_u16(reply.code).ok()?,
                "application/json",
                reply.json,
            )),
            Ok(None) => None,
            _ => Some(crate::trade_http::internal_error()),
        }
    }
}
