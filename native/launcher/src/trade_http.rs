//! TLS-only public trade listener. Authenticated account state stays with the
//! single trading worker while its routes migrate.
use crate::chart_http::{full, proxy, response, Body};
use http_body_util::BodyExt;
use hyper::body::{Body as HttpBody, Incoming};
use hyper::header::{HeaderName, HeaderValue, LOCATION, UPGRADE};
use hyper::{header::HeaderMap, Method, Request, Response, StatusCode};
use nas_market_trading::{
    gateway::{self, Access},
    session_store::SharedSessions,
    Credentials,
};
use std::{env, fs, io, net::SocketAddr, path::PathBuf, sync::Arc};
use tokio_rustls::{
    rustls::{
        pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer},
        ServerConfig,
    },
    TlsAcceptor,
};

pub fn tls() -> io::Result<TlsAcceptor> {
    let cert = env::var_os("TRADING_TLS_CERT").unwrap_or_else(|| "/tls/cert.pem".into());
    let key = env::var_os("TRADING_TLS_KEY").unwrap_or_else(|| "/tls/key.pem".into());
    let certs = CertificateDer::pem_file_iter(cert)
        .map_err(io::Error::other)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(io::Error::other)?;
    let key = PrivateKeyDer::from_pem_file(key).map_err(io::Error::other)?;
    // Same ring provider, TLS 1.2/1.3 and HTTP/1 as the original embedded server.
    let mut config = ServerConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(io::Error::other)?
    .with_no_client_auth()
    .with_single_cert(certs, key)
    .map_err(io::Error::other)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(config)))
}

pub(super) fn secure_headers(res: &mut Response<Body>) {
    const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'";
    for (name, value) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "no-referrer"),
        ("content-security-policy", CSP),
    ] {
        res.headers_mut().insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
}

pub(super) fn session_cookie(header: &str) -> Option<&str> {
    let cookie = header
        .split(';')
        .filter_map(|s| s.split_once('='))
        .filter(|(k, _)| k.trim() == "__Host-nmt-session")
        .map(|(_, v)| v.trim())
        .last()
        .unwrap_or("");
    (!cookie.starts_with('"')).then_some(cookie)
}

enum OperatorAction {
    Agent(crate::agent_settings::Action),
    Notification(crate::notification_routes::Action),
    Token(crate::operator_tokens::Action),
}
impl OperatorAction {
    fn parse(method: &Method, path: &str) -> Option<Self> {
        crate::notification_routes::Action::parse(method, path)
            .map(Self::Notification)
            .or_else(|| crate::operator_tokens::Action::parse(method, path).map(Self::Token))
            .or_else(|| crate::agent_settings::Action::parse(method, path).map(Self::Agent))
    }
    fn needs_body(&self) -> bool {
        matches!(
            self,
            Self::Agent(crate::agent_settings::Action::Save)
                | Self::Notification(crate::notification_routes::Action::Save(_))
                | Self::Token(crate::operator_tokens::Action::Create)
        )
    }
    fn run(
        self,
        db: &std::path::Path,
        bytes: &[u8],
        origin: &str,
    ) -> rusqlite::Result<Option<crate::http_reply::Reply>> {
        match self {
            Self::Notification(action) => action.run(db, bytes, origin),
            Self::Token(action) => Ok(action.run(db, bytes)),
            Self::Agent(action) => action.run(db, bytes),
        }
    }
}

enum Admission {
    Delegate,
    Allowed,
    Drawing(crate::market_forward::Route),
    Logout(String),
    Reply(Response<Body>),
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    password: String,
    setup_code: Option<String>,
}

pub(super) fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

pub(super) fn internal_error() -> Response<Body> {
    response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "text/plain; charset=utf-8",
        "Internal Server Error",
    )
}

pub(super) fn secure_error(code: u16, detail: &str) -> Response<Body> {
    let mut res = response(
        StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        "application/json",
        serde_json::json!({"detail":detail}).to_string(),
    );
    secure_headers(&mut res);
    res
}

pub struct Trade {
    broker_source: Option<String>,
    socket: PathBuf,
    peer: HeaderName,
    public_origin: String,
    credential_root: PathBuf,
    index: PathBuf,
    js_mime: String,
    market_loopback: bool,
    database: Option<PathBuf>,
    schema: Option<bytes::Bytes>,
    upstream_user_agent: HeaderValue,
    sessions: SharedSessions,
    auth_gate: tokio::sync::Mutex<()>,
}

impl Trade {
    pub fn load(socket: PathBuf) -> io::Result<Self> {
        #[derive(serde::Deserialize)]
        struct Config {
            broker_source: Option<String>,
            peer_header: String,
            public_origin: String,
            credential_root: PathBuf,
            #[serde(default)]
            index: PathBuf,
            #[serde(default)]
            js_mime: String,
            #[serde(default)]
            market_loopback: bool,
            database: Option<PathBuf>,
            schema: Option<String>,
            upstream_user_agent: Option<String>,
        }
        let config: Config = serde_json::from_slice(&fs::read(socket.with_extension("json"))?)?;
        let peer =
            HeaderName::from_bytes(config.peer_header.as_bytes()).map_err(io::Error::other)?;
        let sessions = SharedSessions::attach(socket.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        Ok(Self {
            broker_source: config.broker_source,
            socket,
            peer,
            sessions,
            auth_gate: tokio::sync::Mutex::new(()),
            public_origin: config.public_origin,
            credential_root: config.credential_root,
            index: config.index,
            js_mime: config.js_mime,
            market_loopback: config.market_loopback,
            schema: config.schema.map(bytes::Bytes::from),
            database: config.database.filter(|p| {
                p.to_str()
                    .is_some_and(|s| !s.starts_with("file:") && !s.contains(['?', '#']))
            }),
            upstream_user_agent: HeaderValue::from_str(
                config
                    .upstream_user_agent
                    .as_deref()
                    .unwrap_or("nas-market"),
            )
            .map_err(io::Error::other)?,
        })
    }

    fn drawing_token() -> io::Result<String> {
        let database = env::var_os("DB_PATH").map(PathBuf::from)
            .unwrap_or_else(|| "/data/market.sqlite3".into());
        crate::drawing_routes::token(&database)
    }

    fn admit(&self, method: &Method, path: &str, headers: &HeaderMap) -> io::Result<Admission> {
        let header = |name: &str| headers.get(name).map_or(Some(""), |h| h.to_str().ok());
        let (Some(origin), Some(host), Some(site), Some(cookie), Some(csrf), Some(size)) = (
            header("origin"),
            header("host"),
            header("sec-fetch-site"),
            header("cookie"),
            header("x-csrf-token"),
            header("content-length"),
        ) else {
            return Ok(Admission::Delegate);
        };
        let size = if size.is_empty() {
            0
        } else if let Ok(n) = size.parse::<u64>() {
            n.min(524289) as u32
        } else {
            return Ok(Admission::Delegate);
        };
        let Some(cookie) = session_cookie(cookie) else {
            return Ok(Admission::Delegate);
        };
        let now = now();
        let check = gateway::Request {
            scheme: "https",
            method: method.as_str(),
            path,
            length: Some(size),
            origin,
            host,
            public_origin: &self.public_origin,
            cross_site: site == "cross-site",
            cookie,
            csrf,
        };
        let (access, current) = self.sessions.read(|state| {
            let access = state.authorize(check, now);
            let current = if method == Method::GET && path == "/api/trade/auth" {
                state
                    .valid(&gateway::owner(cookie), now)
                    .map(|s| s.csrf.clone())
            } else {
                None
            };
            (access, current)
        })?;
        if let Access::Denied(status, detail) = access {
            return Ok(Admission::Reply(response(
                StatusCode::from_u16(status).unwrap(),
                "application/json",
                serde_json::json!({"detail":detail}).to_string(),
            )));
        }
        if matches!(access, Access::DrawingToken)
            && self.market_loopback
            && matches!(
                *method,
                Method::GET | Method::POST | Method::PATCH | Method::PUT | Method::DELETE
            )
        {
            let Some(authorization) = header("authorization") else {
                return Ok(Admission::Delegate);
            };
            let token = Self::drawing_token()?;
            if !token.is_ascii() {
                return Ok(Admission::Delegate);
            }
            if !nas_market_trading::market_gateway::bearer_matches(authorization, &token) {
                return Ok(Admission::Reply(response(
                    StatusCode::UNAUTHORIZED,
                    "application/json",
                    r#"{"detail":"需要有效的画线 API Token"}"#,
                )));
            }
            if path.split('/').any(|part| matches!(part, "." | "..")) {
                return Ok(Admission::Delegate);
            }
            return Ok(match crate::market_forward::Route::drawing(method, path) {
                Some(route) => Admission::Drawing(route),
                None => Admission::Reply(secure_error(404, "画线接口不存在")),
            });
        }
        if method == Method::POST && path == "/api/trade/logout" {
            if let Access::Session(owner) = access {
                return Ok(Admission::Logout(owner));
            }
        }
        if path.starts_with("/assets/") {
            if let Some(mut res) =
                crate::static_files::asset(&self.index, path, method, headers, &self.js_mime)
            {
                secure_headers(&mut res);
                return Ok(Admission::Reply(res));
            }
            return Ok(Admission::Allowed);
        }
        if method != Method::GET {
            return Ok(Admission::Allowed);
        }
        let mut res = match path {
            "/health" => response(StatusCode::OK, "application/json", r#"{"ok":true}"#),
            "/" => {
                let mut res = Response::new(full(""));
                *res.status_mut() = StatusCode::TEMPORARY_REDIRECT;
                res.headers_mut()
                    .insert(LOCATION, HeaderValue::from_static("/trade"));
                res
            }
            "/api/trade/drawing-token"
                if matches!(access, Access::Session(_))
                    && !host.is_empty()
                    && !headers.contains_key("x-forwarded-proto") =>
            {
                #[derive(serde::Serialize)]
                struct DrawingToken {
                    token: String,
                    base_url: String,
                    scope: &'static str,
                }
                let data = DrawingToken {
                    token: Self::drawing_token()?,
                    base_url: format!("https://{host}"),
                    scope: "drawings_only",
                };
                response(
                    StatusCode::OK,
                    "application/json",
                    serde_json::to_vec(&data)?,
                )
            }
            "/api/trade/auth" => {
                #[derive(serde::Serialize)]
                struct Auth {
                    setup_required: bool,
                    authenticated: bool,
                    csrf: Option<String>,
                }
                let data = Auth {
                    setup_required: Credentials::setup_required_at(&self.credential_root)?,
                    authenticated: current.is_some(),
                    csrf: current,
                };
                response(
                    StatusCode::OK,
                    "application/json",
                    serde_json::to_vec(&data)?,
                )
            }
            p if !p.starts_with("/api/") && p != "/assets" => {
                let Some(res) =
                    crate::static_files::serve(&self.index, method, headers, false, &self.js_mime)
                else {
                    return Ok(Admission::Allowed);
                };
                res
            }
            _ => return Ok(Admission::Allowed),
        };
        secure_headers(&mut res);
        Ok(Admission::Reply(res))
    }

    async fn operator_login(
        self: &Arc<Self>,
        setup: bool,
        login: Login,
    ) -> io::Result<Response<Body>> {
        let trade = Arc::clone(self);
        let (code, message) =
            tokio::task::spawn_blocking(move || -> io::Result<(u16, &'static str)> {
                if !trade.sessions.update(|s| s.admit(now()))? {
                    return Ok((429, "登录尝试过多，请 5 分钟后再试"));
                }
                let credentials = Credentials::existing(&trade.credential_root);
                let result = if setup {
                    credentials.setup(login.setup_code.as_deref().unwrap_or(""), &login.password)
                } else {
                    credentials.verify(&login.password)
                };
                Ok(result?.response())
            })
            .await??;
        if code != 200 {
            return Ok(secure_error(code, message));
        }
        if !setup {
            // Broker locking and strategy disarming stay with their owning process.
            // Never create a replacement session until both have succeeded.
            let (status, message) = self.reset_worker(b'L').await?;
            if status != 200 {
                return Ok(secure_error(status, &message));
            }
        }
        let trade = Arc::clone(self);
        let (token, csrf) = tokio::task::spawn_blocking(move || -> io::Result<_> {
            let (token, csrf) = gateway::new_credentials()?;
            trade
                .sessions
                .update(|s| s.replace(gateway::owner(&token), csrf.clone(), now()))?;
            Ok((token, csrf))
        })
        .await??;
        let mut res = response(
            StatusCode::OK,
            "application/json",
            serde_json::json!({"authenticated":true,"csrf":csrf}).to_string(),
        );
        let cookie = format!(
            "__Host-nmt-session={token}; HttpOnly; Max-Age=28800; Path=/; SameSite=strict; Secure"
        );
        res.headers_mut().insert(
            hyper::header::SET_COOKIE,
            HeaderValue::from_str(&cookie).map_err(io::Error::other)?,
        );
        secure_headers(&mut res);
        Ok(res)
    }

    async fn reset_worker(&self, action: u8) -> io::Result<(u16, String)> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut worker =
            tokio::net::UnixStream::connect(self.socket.with_file_name("login-reset.sock")).await?;
        worker.write_u8(action).await?;
        let mut reply = Vec::new();
        worker.take(8192).read_to_end(&mut reply).await?;
        Ok(serde_json::from_slice(&reply)?)
    }

    async fn operator_logout(self: &Arc<Self>, owner: String) -> io::Result<Response<Body>> {
        let _guard = self.auth_gate.lock().await;
        let trade = Arc::clone(self);
        let revoked = tokio::task::spawn_blocking(move || {
            trade.sessions.update(|s| {
                if s.valid(&owner, now()).is_none() {
                    return false;
                }
                s.revoke(&owner);
                true
            })
        })
        .await??;
        if !revoked {
            return Ok(response(
                StatusCode::UNAUTHORIZED,
                "application/json",
                serde_json::json!({"detail":"请先登录交易平台"}).to_string(),
            ));
        }
        let (status, message) = self.reset_worker(b'O').await?;
        if status != 200 {
            return Ok(secure_error(status, &message));
        }
        let mut res = response(
            StatusCode::OK,
            "application/json",
            serde_json::json!({"message": message}).to_string(),
        );
        let expires = httpdate::fmt_http_date(std::time::SystemTime::now());
        let cookie = format!("__Host-nmt-session=\"\"; expires={expires}; HttpOnly; Max-Age=0; Path=/; SameSite=strict; Secure");
        res.headers_mut().insert(
            hyper::header::SET_COOKIE,
            HeaderValue::from_str(&cookie).map_err(io::Error::other)?,
        );
        secure_headers(&mut res);
        Ok(res)
    }

    pub(super) async fn operator_valid(self: &Arc<Self>, owner: &str) -> bool {
        let trade = Arc::clone(self);
        let owner = owner.to_owned();
        tokio::task::spawn_blocking(move || {
            trade.sessions.read(|s| s.valid(&owner, now()).is_some())
        })
        .await
        .is_ok_and(|valid| valid.unwrap_or(false))
    }

    pub async fn serve(
        self: &Arc<Self>,
        mut req: Request<Incoming>,
        peer: SocketAddr,
        local: SocketAddr,
    ) -> Response<Body> {
        if self.market_loopback && req.headers().contains_key(UPGRADE) {
            if let Some(reply) =
                crate::market_stream::upgrade(self, &mut req, &self.public_origin).await
            {
                return reply;
            }
        }
        let mut admitted = false;
        if !req.headers().contains_key(UPGRADE) && !req.uri().path().contains('%') {
            let trade = Arc::clone(self);
            let method = req.method().clone();
            let path = req.uri().path().to_owned();
            let headers = req.headers().clone();
            match tokio::task::spawn_blocking(move || trade.admit(&method, &path, &headers)).await {
                Ok(Ok(Admission::Reply(res))) => {
                    crate::canonical_reads::observe(req.uri().path(), crate::canonical_reads::Outcome::AuthRejected);
                    return res;
                },
                Ok(Ok(Admission::Allowed)) => admitted = true,
                Ok(Ok(Admission::Drawing(route))) => {
                    if req.body().size_hint().exact().is_some() {
                        let target = SocketAddr::from(([127, 0, 0, 1], 8000));
                        return route.send(target, &self.upstream_user_agent, req.map(BodyExt::boxed_unsync)).await;
                    }
                }
                Ok(Ok(Admission::Logout(owner))) => {
                    let trade = Arc::clone(self);
                    return tokio::spawn(async move {
                        trade
                            .operator_logout(owner)
                            .await
                            .unwrap_or_else(|_| internal_error())
                    })
                    .await
                    .unwrap_or_else(|_| internal_error());
                }
                Ok(Ok(Admission::Delegate)) => {}
                _ => return internal_error(),
            }
        }
        let mut req = req.map(BodyExt::boxed_unsync);
        if admitted {
            if let Some(reply) = crate::analysis_http::serve(&mut req, &self.socket, true).await {
                return reply;
            }
            if let Some(cookie) = req.headers().get("cookie")
                .and_then(|value| value.to_str().ok())
                .and_then(session_cookie)
            {
                if req.method() == Method::GET {
                    if let Some(reply) = crate::broker_read::read(
                        &self.socket,
                        req.uri().path(),
                        req.uri().query().unwrap_or(""),
                        cookie,
                        self.broker_source.as_deref() == Some("opend"),
                    ).await {
                        return reply;
                    }
                } else if let (Some(source), Some(command)) = (
                    self.broker_source.as_deref(),
                    crate::broker_command::Command::route(req.method(), req.uri().path()),
                ) {
                    let owner = gateway::owner(cookie);
                    if let Some(reply) = command.serve(&mut req, &self.socket, source, &owner).await {
                        return reply;
                    }
                }
            }
        }
        if admitted
            && self.market_loopback
            && req.method() == Method::GET
            && req.uri().path() == "/api/trade/api-management/inventory"
        {
            if let Some(local) = self.schema.clone() {
                let remote = crate::market_forward::schema(&self.upstream_user_agent).await;
                return tokio::task::spawn_blocking(move || {
                    crate::api_inventory::response(&local, remote)
                })
                .await
                .ok()
                .flatten()
                .unwrap_or_else(internal_error);
            }
        }
        if admitted && self.market_loopback && req.body().size_hint().exact().is_some() {
            if let Some(route) = crate::market_forward::Route::parse(req.method(), req.uri().path())
            {
                let target = SocketAddr::from(([127, 0, 0, 1], 8000));
                return route.send(target, &self.upstream_user_agent, req).await;
            }
        }
        if admitted {
            if let (Some(options), Some(database)) = (
                crate::analysis_read::Read::parse(&req, "/api/trade/market-analysis"),
                self.database
                    .as_ref()
                    .filter(|path| path.to_str().is_some_and(|p| !p.contains('%')))
                    .cloned(),
            ) {
                if let Ok(Some(mut res)) =
                    tokio::task::spawn_blocking(move || options.read(&database, false)).await
                {
                    secure_headers(&mut res);
                    return res;
                }
            }
            if let (Some(action), Some(database)) = (
                OperatorAction::parse(req.method(), req.uri().path()),
                self.database.clone(),
            ) {
                let mut bytes = bytes::Bytes::new();
                let needs_body = action.needs_body();
                if !needs_body || crate::chart_http::small_json(&req) {
                    if needs_body {
                        let body = std::mem::replace(req.body_mut(), full(""));
                        let Ok(data) = body.collect().await else {
                            return secure_error(422, "请求字段或格式不正确");
                        };
                        bytes = data.to_bytes();
                        *req.body_mut() = full(bytes.clone());
                    }
                    let origin = self.public_origin.clone();
                    match tokio::task::spawn_blocking(move || {
                        action.run(&database, &bytes, &origin)
                    })
                    .await
                    {
                        Ok(Ok(Some(reply))) => {
                            let mut res = response(
                                StatusCode::from_u16(reply.code).unwrap(),
                                "application/json",
                                reply.json,
                            );
                            secure_headers(&mut res);
                            return res;
                        }
                        Ok(Ok(None)) => {}
                        _ => return internal_error(),
                    }
                }
            }
        }
        let auth_path = percent_encoding::percent_decode_str(req.uri().path())
            .decode_utf8()
            .ok()
            .and_then(|p| match p.as_ref() {
                "/api/trade/setup" => Some(true),
                "/api/trade/login" => Some(false),
                _ => None,
            });
        // For authentication this declared size is rejected by the worker as well.
        // Preserve streaming if a noncanonical header made the local policy delegate.
        let oversized = req
            .body()
            .size_hint()
            .exact()
            .is_some_and(|size| size > 32_768);
        if let Some(setup) = auth_path.filter(|_| {
            !oversized && req.method() == Method::POST && !req.headers().contains_key(UPGRADE)
        }) {
            // Parse the body before serializing login attempts so a slow upload
            // does not hold the credential lock. Rebuild it for the schema fallback.
            let normal = crate::chart_http::small_json(&req);
            let incoming = std::mem::replace(req.body_mut(), full(""));
            let Ok(body) = incoming.collect().await else {
                return secure_error(422, "请求字段或格式不正确");
            };
            let bytes = body.to_bytes();
            let login = if admitted && normal {
                serde_json::from_slice::<Login>(&bytes).ok()
            } else {
                None
            };
            *req.body_mut() = full(bytes);
            // Complete an admitted login if the browser closes during password
            // verification or broker reset. The next login waits for its outcome.
            let trade = Arc::clone(self);
            return tokio::spawn(async move {
                let _guard = trade.auth_gate.lock().await;
                match login {
                    Some(login) => trade
                        .operator_login(setup, login)
                        .await
                        .unwrap_or_else(|_| internal_error()),
                    None => trade.forward(req, peer, local).await,
                }
            })
            .await
            .unwrap_or_else(|_| internal_error());
        }
        self.forward(req, peer, local).await
    }

    async fn forward(
        &self,
        req: Request<Body>,
        peer: SocketAddr,
        local: SocketAddr,
    ) -> Response<Body> {
        crate::canonical_reads::compatibility(req.uri().path());
        proxy(&self.socket, &self.peer, req, peer, local)
            .await
            .unwrap_or_else(|_| {
                response(
                    StatusCode::BAD_GATEWAY,
                    "application/json",
                    r#"{"detail":"交易服务暂不可用"}"#,
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failed_broker_reset_keeps_current_operator_session() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let root = tempfile::tempdir().unwrap();
        let _store = nas_market_trading::session_store::SessionStore::create(root.path()).unwrap();
        Credentials::open(root.path()).unwrap();
        let socket = root.path().join("trade.sock");
        fs::write(
            socket.with_extension("json"),
            serde_json::to_vec(&serde_json::json!({
                "peer_header":"x-test-peer","public_origin":"","credential_root":root.path()
            }))
            .unwrap(),
        )
        .unwrap();
        let trade = Arc::new(Trade::load(socket).unwrap());
        let pwd = "fixture-password";
        let code = fs::read_to_string(root.path().join("setup-code.txt")).unwrap();
        let issued = trade
            .operator_login(
                true,
                Login {
                    password: pwd.into(),
                    setup_code: Some(code),
                },
            )
            .await
            .unwrap();
        assert_eq!(issued.status(), 200);
        let token = issued.headers()[hyper::header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .strip_prefix("__Host-nmt-session=")
            .unwrap();
        let owner = gateway::owner(token);
        let worker = tokio::net::UnixListener::bind(root.path().join("login-reset.sock")).unwrap();
        let callback = tokio::spawn(async move {
            let (mut stream, _) = worker.accept().await.unwrap();
            assert_eq!(stream.read_u8().await.unwrap(), b'L');
            stream.write_all(br#"[503,"offline"]"#).await.unwrap();
        });
        let res = trade
            .operator_login(
                false,
                Login {
                    password: pwd.into(),
                    setup_code: None,
                },
            )
            .await
            .unwrap();
        callback.await.unwrap();
        assert_eq!(res.status(), 503);
        assert!(res.headers().get(hyper::header::SET_COOKIE).is_none());
        assert_eq!(
            res.collect().await.unwrap().to_bytes(),
            r#"{"detail":"offline"}"#
        );
        assert!(trade
            .sessions
            .read(|s| s.valid(&owner, now()).is_some())
            .unwrap());
    }

    #[tokio::test]
    async fn logout_revokes_before_the_broker_can_report_a_lock_failure() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let root = tempfile::tempdir().unwrap();
        let mut state =
            nas_market_trading::session_store::SessionStore::create(root.path()).unwrap();
        let socket = root.path().join("trade.sock");
        let config = serde_json::json!({"peer_header":"x-test-peer","public_origin":"","credential_root":root.path()});
        fs::write(
            socket.with_extension("json"),
            serde_json::to_vec(&config).unwrap(),
        )
        .unwrap();
        let trade = Arc::new(Trade::load(socket).unwrap());
        let owner = gateway::owner("fixture");
        state
            .update(|s| s.replace(owner.clone(), "fixture-csrf".into(), now()))
            .unwrap();
        let worker = tokio::net::UnixListener::bind(root.path().join("login-reset.sock")).unwrap();
        let logout = tokio::spawn({
            let trade = trade.clone();
            let owner = owner.clone();
            async move { trade.operator_logout(owner).await.unwrap() }
        });
        let (mut stream, _) = worker.accept().await.unwrap();
        assert_eq!(stream.read_u8().await.unwrap(), b'O');
        assert!(trade
            .sessions
            .read(|s| s.valid(&owner, now()).is_none())
            .unwrap());
        let note = "已退出平台；券商锁定尚未确认，请在券商端检查";
        stream
            .write_all(&serde_json::to_vec(&(200, note)).unwrap())
            .await
            .unwrap();
        drop(stream);
        let reply = logout.await.unwrap();
        assert!(reply.headers()[hyper::header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0"));
        let data: serde_json::Value =
            serde_json::from_slice(&reply.collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(data["message"], note);
        assert_eq!(trade.operator_logout(owner).await.unwrap().status(), 401);
    }

    #[tokio::test]
    async fn account_admission_and_auth_status_share_the_worker_session() {
        let root = tempfile::tempdir().unwrap();
        let mut state =
            nas_market_trading::session_store::SessionStore::create(root.path()).unwrap();
        let socket = root.path().join("trade.sock");
        let config = serde_json::json!({"peer_header":"x-test-peer","public_origin":"https://example.test","credential_root":root.path()});
        fs::write(
            socket.with_extension("json"),
            serde_json::to_vec(&config).unwrap(),
        )
        .unwrap();
        let trade = Trade::load(socket).unwrap();
        let reply = |method: &Method, path: &str, headers: &HeaderMap| match trade
            .admit(method, path, headers)
            .unwrap()
        {
            Admission::Reply(res) => Some(res),
            Admission::Allowed => None,
            Admission::Drawing(_) | Admission::Logout(_) | Admission::Delegate => panic!("unexpected admission"),
        };
        let mut headers = HeaderMap::new();
        let auth = reply(&Method::GET, "/api/trade/auth", &headers).unwrap();
        assert_eq!(
            auth.collect().await.unwrap().to_bytes(),
            r#"{"setup_required":true,"authenticated":false,"csrf":null}"#
        );
        assert_eq!(
            reply(&Method::GET, "/api/trade/accounts", &headers)
                .unwrap()
                .status(),
            401
        );
        state
            .update(|s| s.replace(gateway::owner("fixture"), "test-csrf".into(), 4e9))
            .unwrap();
        headers.insert(
            "cookie",
            HeaderValue::from_static("__Host-nmt-session=fixture"),
        );
        headers.insert("origin", HeaderValue::from_static("https://example.test"));
        let auth = reply(&Method::GET, "/api/trade/auth", &headers).unwrap();
        assert_eq!(
            auth.collect().await.unwrap().to_bytes(),
            r#"{"setup_required":true,"authenticated":true,"csrf":"test-csrf"}"#
        );
        assert_eq!(
            reply(&Method::POST, "/api/trade/preview", &headers)
                .unwrap()
                .status(),
            403
        );
        headers.insert("x-csrf-token", HeaderValue::from_static("test-csrf"));
        assert!(reply(&Method::POST, "/api/trade/preview", &headers).is_none());
        state
            .update(|s| s.revoke(&gateway::owner("fixture")))
            .unwrap();
        assert_eq!(
            reply(&Method::GET, "/api/trade/accounts", &headers)
                .unwrap()
                .status(),
            401
        );
    }
}
