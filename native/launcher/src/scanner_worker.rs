//! Authorize scanner actions before touching the journal or the live scheduler.
//! Keep queue changes and runner cancellation with the process that owns them.
use crate::{
    broker_read::exchange,
    chart_http::{full, response, small_json, Body},
    http_reply::Reply,
    scanner::authorize,
};
use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::{
    header::{HeaderValue, AUTHORIZATION, RETRY_AFTER, WWW_AUTHENTICATE},
    Method, Request, Response, StatusCode,
};
use nas_market_trading::scopes;
use serde_json::{json, value::RawValue};
use std::path::Path;

enum Action {
    Query(crate::market_read::Query),
    Chart(crate::chart_command::Command),
    Run,
    Retry,
    Control(&'static str),
    Create,
    Stock,
    Edit,
    Monitors,
    Monitor,
    Enable(bool),
    Delete,
    InvalidAction,
}

pub struct Route {
    action: Action,
    id: String,
    scope: Option<&'static str>,
}

#[derive(serde::Deserialize)]
struct Run {
    request_id: Option<String>,
    #[serde(default)]
    force: bool,
    #[serde(default = "default_reuse")]
    reuse_seconds: u32,
}

fn default_reuse() -> u32 {
    86400
}

#[derive(serde::Deserialize)]
struct Job {
    complete: bool,
    status: String,
    retry_after_seconds: Option<u64>,
}

fn reject(reply: Reply) -> Response<Body> {
    let mut res = response(
        StatusCode::from_u16(reply.code).unwrap(),
        "application/json",
        reply.json,
    );
    if reply.code == 401 {
        res.headers_mut()
            .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    res
}

fn failed() -> Response<Body> {
    response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "text/plain; charset=utf-8",
        "Internal Server Error",
    )
}

impl Route {
    pub fn parse(method: &Method, path: &str, args: &str) -> Option<Self> {
        if method == Method::POST {
            if let Some(command) = crate::chart_command::Command::parse(path) {
                return Some(Self {
                    action: Action::Chart(command),
                    id: String::new(),
                    scope: None,
                });
            }
        }
        if let Some(query) = crate::market_read::Query::parse(method, path, args) {
            let scope = path
                .starts_with("/api/v1/")
                .then(|| scopes::required(method.as_str(), path, false));
            return Some(Self {
                action: Action::Query(query),
                id: String::new(),
                scope,
            });
        }
        let (prefix, api) = if path.starts_with("/api/v1/") {
            ("/api/v1/", true)
        } else {
            ("/api/scanner/", false)
        };
        let suffix = percent_encoding::percent_decode_str(path.strip_prefix(prefix)?)
            .decode_utf8()
            .ok()?;
        let fields: Vec<_> = suffix.split('/').collect();
        if fields.contains(&"") {
            return None;
        }
        let action = match (method, fields.as_slice()) {
            (&Method::POST, ["plans", _, "run"]) => Action::Run,
            (&Method::POST, ["jobs", _, "retry"]) => Action::Retry,
            (&Method::POST, ["jobs", _, "pause"]) => Action::Control("pause"),
            (&Method::POST, ["jobs", _, "resume"]) => Action::Control("resume"),
            (&Method::POST, ["jobs", _, "cancel"]) => Action::Control("cancel"),
            (&Method::POST, ["monitors"]) => Action::Create,
            (&Method::POST, ["stock-watches"]) => Action::Stock,
            (&Method::PUT, ["monitors", _]) => Action::Edit,
            (&Method::GET, ["monitors"]) => Action::Monitors,
            (&Method::GET, ["monitors", _]) => Action::Monitor,
            (&Method::DELETE, ["monitors", _]) => Action::Delete,
            (&Method::POST, ["monitors", _, "start"]) => Action::Enable(true),
            (&Method::POST, ["monitors", _, "pause"]) => Action::Enable(false),
            (&Method::POST, ["monitors", _, _]) => Action::InvalidAction,
            _ => return None,
        };
        let scope =
            api.then(|| scopes::required(method.as_str(), &format!("{prefix}{suffix}"), false));
        Some(Self {
            action,
            id: fields.get(1).copied().unwrap_or_default().to_owned(),
            scope,
        })
    }

    async fn check(&self, db: &Path, headers: &hyper::HeaderMap) -> Option<Result<(), Reply>> {
        let Some(scope) = self.scope else {
            return Some(Ok(()));
        };
        let token = headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split_once(' '))
            .filter(|(scheme, token)| scheme.eq_ignore_ascii_case("bearer") && !token.is_empty());
        let Some((_, token)) = token else {
            return Some(Err(Reply::detail(401, "需要 Bearer API token")));
        };
        let token = token.to_owned();
        let db = db.to_owned();
        tokio::task::spawn_blocking(move || {
            let conn = rusqlite::Connection::open_with_flags(
                db,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .ok()?;
            authorize(&conn, &token, scope).ok()?
        })
        .await
        .ok()?
    }

    fn command(&self, body: Bytes, key: Option<&str>) -> Option<Result<Vec<u8>, Reply>> {
        let source = if self.scope.is_some() {
            "api"
        } else {
            "browser"
        };
        let id = &self.id;
        let message = match self.action {
            Action::Chart(command) => return command.encode(&body).map(Ok),
            Action::Query(ref query) => return Some(Ok(query.request.clone())),
            Action::Create | Action::Stock | Action::Edit | Action::Enable(_) => return None,
            Action::Run => {
                // Serde also accepts positional struct arrays. This API requires an object.
                if body.trim_ascii_start().starts_with(b"[") {
                    return None;
                }
                let mut run = if body.is_empty() {
                    None
                } else {
                    serde_json::from_slice::<Option<Run>>(&body).ok()?
                }
                .unwrap_or(Run {
                    request_id: None,
                    force: false,
                    reuse_seconds: default_reuse(),
                });
                // Leave coercions and model validation details to the compatibility handler.
                if run.reuse_seconds > 604800
                    || run
                        .request_id
                        .as_ref()
                        .is_some_and(|r| !(1..=128).contains(&r.chars().count()))
                {
                    return None;
                }
                if let Some(key) = key.filter(|k| !k.is_empty()) {
                    if run.request_id.as_deref().is_some_and(|v| v != key) {
                        return Some(Err(Reply::detail(409, "请求头与请求体的幂等编号不一致")));
                    }
                    run.request_id = Some(key.to_owned());
                }
                json!([
                    "run",
                    [id, run.request_id, run.force, run.reuse_seconds, source]
                ])
            }
            Action::Retry => json!(["retry", [id, source]]),
            Action::Control(action) => json!(["control", [id, action]]),
            Action::Monitors => json!(["monitors", []]),
            Action::Monitor => json!(["monitors", [id]]),
            Action::Delete => json!(["delete", [id]]),
            Action::InvalidAction => {
                return Some(Err(Reply::detail(422, "操作须为 start 或 pause")))
            }
        };
        Some(Ok(serde_json::to_vec(&message).ok()?))
    }

    fn query_success(read: &crate::market_read::Query, payload: Vec<u8>) -> Response<Body> {
        let mut res = response(StatusCode::OK, "application/json", payload);
        if read.private_no_store {
            res.headers_mut().insert(hyper::header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
        }
        res
    }

    fn reply(&self, code: u16, bytes: Vec<u8>) -> Option<Response<Body>> {
        let mut status = StatusCode::from_u16(code).ok()?;
        let mut retry = None;
        let mut data = bytes;
        if status == StatusCode::OK {
            match self.action {
                Action::Run | Action::Retry => {
                    let job: Job = serde_json::from_slice(&data).ok()?;
                    if !job.complete
                        && !(matches!(self.action, Action::Run) && job.status == "paused")
                    {
                        status = StatusCode::ACCEPTED;
                    }
                    retry = job.retry_after_seconds.filter(|&v| v > 0);
                }
                Action::Monitors => data = [br#"{"items":"#.as_slice(), &data, b"}"].concat(),
                Action::Monitor
                | Action::Enable(_)
                | Action::Create
                | Action::Stock
                | Action::Edit => {
                    let rows: Vec<&RawValue> = serde_json::from_slice(&data).ok()?;
                    let Some(row) = rows.first() else {
                        return Some(reject(Reply::detail(404, "记录不存在")));
                    };
                    data = row.get().as_bytes().to_vec();
                }
                _ => {}
            }
        }
        let mut res = response(status, "application/json", data);
        if let Some(seconds) = retry {
            res.headers_mut()
                .insert(RETRY_AFTER, HeaderValue::from(seconds));
        }
        Some(res)
    }

    async fn committed_monitor(&self, db: &Path, socket: &Path, id: String) -> Response<Body> {
        // A failed projection can only retry a read, never the original write.
        if let Some(rows) = crate::monitor_read::read(db, socket, Some(id.clone())).await {
            return self.reply(200, rows).unwrap_or_else(failed);
        }
        let query = json!(["monitors", [id]]).to_string();
        match exchange(&socket.with_file_name("scanner.sock"), query.as_bytes()).await {
            Ok((code, data)) => self.reply(code, data).unwrap_or_else(failed),
            Err(_) => failed(),
        }
    }

    pub async fn serve(
        self,
        db: &Path,
        socket: &Path,
        req: &mut Request<Body>,
        manifest: Option<&str>,
    ) -> Option<Response<Body>> {
        let mut bytes = Bytes::new();
        if matches!(
            self.action,
            Action::Chart(_) | Action::Run | Action::Create | Action::Edit | Action::Stock
        ) {
            if !small_json(req) {
                return None;
            }
            let body = std::mem::replace(req.body_mut(), full(Bytes::new()));
            let Ok(body) = body.collect().await else {
                return Some(reject(Reply::detail(
                    400,
                    "There was an error parsing the body",
                )));
            };
            bytes = body.to_bytes();
            *req.body_mut() = full(bytes.clone());
        }
        let key = req
            .headers()
            .get("idempotency-key")
            .map(|v| v.to_str())
            .transpose()
            .ok()?;
        if !bytes.is_empty() {
            // JSON decoding precedes authorization in the public contract.
            serde_json::from_slice::<&RawValue>(&bytes).ok()?;
        }
        if let Err(reply) = self.check(db, req.headers()).await? {
            crate::canonical_reads::observe(req.uri().path(), crate::canonical_reads::Outcome::AuthRejected);
            return Some(reject(reply));
        }
        if let (Action::Query(query), Some(manifest)) = (&self.action, manifest) {
            if let Some(cache) = query.cache.clone() {
                let path = db.to_owned();
                let manifest = manifest.to_owned();
                let hit = tokio::task::spawn_blocking(move || {
                    cache.read(&path, &manifest, crate::trade_http::now())
                }).await;
                if let Ok(Some(raw)) = hit {
                    if let Some(data) = query.project(db, raw).await {
                        return Some(response(StatusCode::OK, "application/json", data));
                    }
                }
            }
        }
        if matches!(self.action, Action::Monitors | Action::Monitor) {
            let id = matches!(self.action, Action::Monitor).then(|| self.id.clone());
            // Unusual historical rows and OS-only time zones use the scheduler adapter.
            if let Some(rows) = crate::monitor_read::read(db, socket, id).await {
                return self.reply(200, rows);
            }
        }
        use crate::monitor_write::{self, Change, Outcome};
        let change = match self.action {
            Action::Create | Action::Stock => Some(Change::Create(
                bytes.clone(),
                matches!(self.action, Action::Stock),
            )),
            Action::Delete => Some(Change::Delete),
            Action::Enable(enabled) => Some(Change::Enable(enabled)),
            Action::Edit => Some(Change::Edit(bytes.clone())),
            _ => None,
        };
        if let Some(change) = change {
            match monitor_write::apply(db, &self.id, change).await {
                Outcome::Created(id) => return Some(self.committed_monitor(db, socket, id).await),
                Outcome::Updated => {
                    return Some(self.committed_monitor(db, socket, self.id.clone()).await)
                }
                Outcome::Rejected(reply) => return Some(reject(reply)),
                Outcome::Failed => return Some(failed()),
                Outcome::Unsupported => return None,
                Outcome::Deleted => {
                    return self.reply(
                        200,
                        serde_json::to_vec(&json!({"deleted":true,"id":self.id}))
                            .expect("monitor deletion reply"),
                    )
                }
                Outcome::NeedsRunner => {}
            }
        }
        let command = match self.command(bytes, key)? {
            Ok(cmd) => cmd,
            Err(reply) => return Some(reject(reply)),
        };
        if command.len() > nas_market_trading::worker_protocol::MAX_REQUEST {
            return None;
        }
        // Once sent, even a lost reply may represent a committed write. Never proxy it again.
        Some(
            match exchange(&socket.with_file_name("scanner.sock"), &command).await {
                Ok((200, data)) if matches!(self.action, Action::Query(_)) => {
                    let Action::Query(read) = &self.action else {
                        unreachable!()
                    };
                    crate::canonical_reads::observe(req.uri().path(), crate::canonical_reads::Outcome::reply(200));
                    match read.project(db, data).await {
                        Some(payload) => Self::query_success(read, payload),
                        None => failed(),
                    }
                }
                Ok((code, data)) => {
                    crate::canonical_reads::observe(req.uri().path(), crate::canonical_reads::Outcome::reply(code));
                    self.reply(code, data).unwrap_or_else(failed)
                },
                Err(_) => {
                    crate::canonical_reads::observe(req.uri().path(), crate::canonical_reads::Outcome::WorkerError);
                    failed()
                },
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn browser_inbox_worker_frame_and_scope_without_sockets() {
        use nas_market_trading::market_gateway::{authorize, Access};
        for (method, query, expected) in [
            (Method::GET, "", json!(["inbox", [0, 0]])),
            (Method::POST, "field=read&cursor=8", json!(["inbox", [8, 0]])),
            (Method::POST, "field=clear&cursor=8", json!(["inbox", [8, 8]])),
        ] {
            let route = Route::parse(&method, "/api/scanner/inbox", query).unwrap();
            assert!(route.scope.is_none());
            // Browser requests use the existing outer HTTP access policy; the
            // inner route must not create a new bearer scope or open a DB.
            assert!(matches!(route.check(Path::new("/no-db"), &Default::default()).await, Some(Ok(()))));
            let bytes = route.command(Bytes::new(), None).unwrap().ok().unwrap();
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(), expected);
            let payload = r#"{"detail":"通知位置已变化，请刷新"}"#;
            let reply = route.reply(422, payload.as_bytes().to_vec()).unwrap();
            assert_eq!(reply.status(), 422);
            assert_eq!(&reply.collect().await.unwrap().to_bytes()[..], payload.as_bytes());
            assert!(Route::parse(&method, "/api/v1/inbox", query).is_none());
        }
        assert!(matches!(authorize("GET", "/api/scanner/inbox", "", "", "", false), Access::Denied(401, _)));
        assert!(matches!(authorize("POST", "/api/scanner/inbox", "", "", "cross-site", true), Access::Denied(403, _)));
        assert!(matches!(authorize("POST", "/api/scanner/inbox", "", "", "same-origin", true), Access::Allow));
        for query in ["field=read&cursor=1.0", "field=clear&cursor=0", "field=clear&cursor=x"] {
            assert!(Route::parse(&Method::POST, "/api/scanner/inbox", query).is_none());
        }
    }

    #[tokio::test]
    async fn canonical_scoped_and_liquidity_frames_without_socket() {
        let chan = Route::parse(&Method::GET, "/api/v1/chan", "symbol=US.QQQ&period=1m");
        let liquidity = Route::parse(&Method::GET, "/api/radar/liquidity", "market=CN");
        if !crate::canonical_reads::enabled() {
            assert!(chan.is_none() && liquidity.is_none());
            return;
        }
        let chan = chan.unwrap();
        let liquidity = liquidity.unwrap();
        assert_eq!(chan.scope, Some("read"));
        assert_eq!(liquidity.scope, None);
        for (route, expected) in [
            (&chan, json!(["chan", ["US.QQQ","1m","regular",null,false,false]])),
            (&liquidity, json!(["radar",["heatmap","CN","liquidity",""]])),
        ] {
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&route.command(Bytes::new(), None).unwrap().ok().unwrap()).unwrap(), expected);
            let Action::Query(q) = &route.action else { panic!("not query") };
            assert!(q.cache.is_none());
            let reply = Route::query_success(q, b"{}".to_vec());
            assert_eq!(reply.headers().get(hyper::header::CACHE_CONTROL).map(|v| v.to_str().unwrap()), if route.scope.is_some() { Some("private, no-store") } else { None });
        }
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("auth.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch("CREATE TABLE scan_tokens(digest TEXT, scopes TEXT, revoked INTEGER);").unwrap();
        for (token, grants) in [("fixture-read", r#"["read"]"#), ("fixture-manage", r#"["manage"]"#)] {
            conn.execute("INSERT INTO scan_tokens VALUES(?1,?2,0)", (nas_market_trading::gateway::owner(token), grants)).unwrap();
        }
        conn.execute("INSERT INTO scan_tokens VALUES(?1,?2,1)", (nas_market_trading::gateway::owner("fixture-revoked"), r#"["read"]"#)).unwrap();
        for (token, code, detail) in [
            ("Bearer fixture-revoked", 401, "Token 无效或已撤销"),
            ("", 401, "需要 Bearer API token"),
            ("Bearer unknown", 401, "Token 无效或已撤销"),
            ("Bearer fixture-manage", 403, "Token 缺少 read 权限"),
            ("bEaReR fixture-read", 200, ""),
        ] {
            let mut headers = hyper::HeaderMap::new();
            if !token.is_empty() { headers.insert(AUTHORIZATION, HeaderValue::from_str(token).unwrap()); }
            match chan.check(&db, &headers).await.unwrap() {
                Ok(()) => assert_eq!(code, 200),
                Err(err) => {
                    let res = reject(err);
                    assert_eq!(res.status(), code);
                    assert_eq!(res.headers().contains_key(WWW_AUTHENTICATE), code == 401);
                    assert_eq!(serde_json::from_slice::<serde_json::Value>(&res.collect().await.unwrap().to_bytes()).unwrap(), json!({"detail":detail}));
                }
            }
        }
        assert!(Route::parse(&Method::GET, "/api/radar/liquidity", "market=CN&page=flows").is_none());
        assert!(Route::parse(&Method::GET, "/api/v1/chan", "symbol=US.QQQ&period=1m&overlay=true").is_none());
    }

    #[test]
    fn scanner_run_and_retry_have_distinct_pause_contracts() {
        let paused = br#"{"complete":false,"status":"paused"}"#;
        for (path, status) in [
            ("/api/scanner/plans/x/run", 200),
            ("/api/v1/jobs/x/retry", 202),
        ] {
            let route = Route::parse(&Method::POST, path, "").unwrap();
            assert_eq!(route.reply(200, paused.to_vec()).unwrap().status(), status);
            let pending = route
                .reply(
                    200,
                    br#"{"complete":false,"status":"running","retry_after_seconds":5}"#.to_vec(),
                )
                .unwrap();
            assert_eq!(pending.status(), 202);
            assert_eq!(pending.headers()[RETRY_AFTER], "5");
        }
    }

    #[test]
    fn scoped_reads_and_writes_are_distinct_from_browser_routes() {
        for (method, path, scope) in [
            (Method::GET, "/api/v1/monitors", Some("read")),
            (Method::GET, "/api/v1/bars", Some("read")),
            (Method::PUT, "/api/v1/monitors/m", Some("manage")),
            (Method::POST, "/api/v1/jobs/j/cancel", Some("manage")),
            (Method::POST, "/api/scanner/jobs/j/cancel", None),
        ] {
            assert_eq!(
                Route::parse(&method, path, "symbol=US.A").unwrap().scope,
                scope
            );
        }
    }
}
