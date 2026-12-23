//! Public chart listener. The remaining ASGI routes share a private Unix socket.
use crate::{public_settings, scanner};
use bytes::Bytes;
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full};
use hyper::body::{Body as HttpBody, Incoming};
use hyper::header::{HeaderName, HeaderValue, CACHE_CONTROL, CONTENT_TYPE, UPGRADE};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use nas_market_settings::Key;
use nas_market_trading::market_gateway::{self, Access};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering, Arc};
use std::{env, fs, io};
use tokio::net::{TcpListener, UnixStream};
use tokio::sync::watch;
use tokio::task::JoinSet;

pub(crate) type Body = UnsyncBoxBody<Bytes, hyper::Error>;

pub(crate) fn full(data: impl Into<Bytes>) -> Body {
    Full::new(data.into())
        .map_err(|never| match never {})
        .boxed_unsync()
}

pub(crate) fn response(
    status: StatusCode,
    kind: &'static str,
    data: impl Into<Bytes>,
) -> Response<Body> {
    let mut res = Response::new(full(data));
    *res.status_mut() = status;
    res.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    res
}

pub(crate) fn small_json(req: &Request<Body>) -> bool {
    let can_read = req
        .body()
        .size_hint()
        .exact()
        .is_some_and(|size| size <= 131_072);
    let json = req.headers().get(CONTENT_TYPE).map_or(true, |v| {
        v.to_str().ok().is_some_and(|v| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
    });
    can_read && json
}

#[derive(serde::Deserialize)]
struct Config {
    index: PathBuf,
    database: PathBuf,
    lan_origin: String,
    public_origin: String,
    peer_header: String,
    schema: Option<String>,
    #[serde(default)]
    js_mime: String,
    #[serde(flatten)]
    scanner: scanner::Sources,
    cache_retention: Option<[i64; 3]>,
    chart_cache: Option<crate::chart_cache::Config>,
}

struct Chart {
    directory: crate::symbol_search::Directory,
    socket: PathBuf,
    config: Config,
    metadata: HeaderName,
    trusted_header: String,
    relay: Option<Relay>,
}

impl Chart {
    fn load(socket: PathBuf) -> io::Result<Self> {
        let config: Config = serde_json::from_slice(&fs::read(socket.with_extension("json"))?)?;
        let metadata = HeaderName::from_bytes(config.peer_header.as_bytes())
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        Ok(Self {
            directory: Default::default(),
            socket,
            config,
            metadata,
            relay: None,
            trusted_header: env::var("TRUSTED_USER_HEADER").unwrap_or_default(),
        })
    }

    fn entry(&self, relay: bool, lan_tls: bool) -> Option<Response<Body>> {
        let html = fs::read_to_string(&self.config.index)
            .ok()?
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let page = market_gateway::public_html(
            &html, &self.config.lan_origin, &self.config.public_origin,
        );
        let page = if lan_tls {
            page.replacen("<html ", "<html data-lan-tls=\"1\" ", 1)
        } else if relay {
            page.replacen("<html ", "<html data-relay=\"1\" data-lan-upgrade=\"1\" ", 1)
        } else if self.relay.is_some() {
            page.replacen("<html ", "<html data-lan-upgrade=\"1\" ", 1)
        } else {
            page
        };
        let mut res = response(StatusCode::OK, "text/html; charset=utf-8", page);
        if relay {
            crate::trade_http::secure_headers(&mut res);
        } else {
            res.headers_mut().insert(
                CACHE_CONTROL,
                HeaderValue::from_static("no-store, max-age=0"),
            );
        }
        Some(res)
    }

    fn trading_config(&self, req: &Request<Body>) -> Option<Response<Body>> {
        let lan = &self.config.lan_origin;
        let local_host = if lan.is_empty() {
            false
        } else {
            let hostname = |authority: &str| -> Option<String> {
                // Noncanonical Host forms are interpreted by the ASGI URL parser.
                if !authority.is_ascii() || authority.contains(['@', '/', '?', '#', '%']) {
                    return None;
                }
                let parsed = authority.parse::<hyper::http::uri::Authority>().ok()?;
                let host = parsed.host();
                if !host.starts_with('[') && authority.matches(':').count() > 1 {
                    return None;
                }
                Some(host.to_ascii_lowercase())
            };
            let host = req.headers().get(hyper::header::HOST)?.to_str().ok()?;
            hostname(host)? == hostname(lan.strip_prefix("https://")?)?
        };
        let url = market_gateway::trading_url(lan, &self.config.public_origin, local_host);
        Some(response(
            StatusCode::OK,
            "application/json",
            serde_json::json!({"url":url}).to_string(),
        ))
    }

    fn setting(
        &self,
        key: &str,
        kind: Key,
        query: public_settings::Query,
    ) -> Option<Response<Body>> {
        let json = public_settings::read(&self.config.database, key, kind, query)?;
        let mut res = response(StatusCode::OK, "application/json", json);
        if kind == Key::Theme {
            res.headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        }
        Some(res)
    }

    fn trusted(&self, req: &Request<Body>) -> bool {
        self.trusted_header.is_empty()
            || req
                .headers()
                .get(&self.trusted_header)
                .is_some_and(|value| !value.as_bytes().is_empty())
    }

    fn access(&self, req: &Request<Body>) -> Option<Access> {
        let trusted = self.trusted(req);
        let header = |name| {
            req.headers()
                .get(name)
                .map(|v| v.to_str())
                .transpose()
                .ok()
                .map(|v| v.unwrap_or(""))
        };
        let origin = header("origin")?;
        let site = header("sec-fetch-site")?;
        let mut base = String::new();
        if !matches!(
            req.method(),
            &Method::GET | &Method::HEAD | &Method::OPTIONS
        ) && (req.uri().path() == "/api/settings/theme"
            || req.uri().path().starts_with("/api/scanner/")
            || req.uri().path().starts_with("/api/review/"))
            && !origin.is_empty()
            && !matches!(site, "same-origin" | "cross-site")
        {
            // The ASGI host resolves trusted forwarded schemes. It also handles HTTP/1.0 without Host.
            if req.headers().contains_key("x-forwarded-proto") {
                return None;
            }
            let host = req.headers().get("host")?.to_str().ok()?;
            base = format!("http://{host}");
        }
        Some(market_gateway::authorize(
            req.method().as_str(),
            req.uri().path(),
            origin,
            &base,
            site,
            trusted,
        ))
    }

    async fn write(
        self: &Arc<Self>,
        req: Request<Body>,
        key: String,
        kind: Key,
    ) -> Result<Response<Body>, Request<Body>> {
        if !small_json(&req) {
            return Err(req);
        }
        let (parts, data) = req.into_parts();
        let Ok(data) = data.collect().await else {
            return Ok(response(
                StatusCode::BAD_REQUEST,
                "application/json",
                r#"{"detail":"There was an error parsing the body"}"#,
            ));
        };
        let bytes = data.to_bytes();
        let input = bytes.clone();
        let chart = self.clone();
        match tokio::task::spawn_blocking(move || {
            public_settings::put(&chart.config.database, &key, kind, &input)
        })
        .await
        {
            Ok(Some(Ok(reply))) => Ok(response(
                StatusCode::from_u16(reply.code).unwrap(),
                "application/json",
                reply.json,
            )),
            Ok(None) => Err(Request::from_parts(parts, full(bytes))),
            _ => Ok(response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "text/plain; charset=utf-8",
                "Internal Server Error",
            )),
        }
    }

    async fn serve(
        self: Arc<Self>,
        req: Request<Incoming>,
        peer: SocketAddr,
        local: SocketAddr,
        lan_tls: bool,
    ) -> Result<Response<Body>, Infallible> {
        let relay = self.relay.as_ref().filter(|r| lan_tls || r.peer == peer.ip());
        let lan_origin = if lan_tls {
            let Some(origin) = lan_chart_origin(&self.config.lan_origin, &req) else {
                return Ok(crate::trade_http::secure_error(403, "局域网入口不匹配"));
            };
            Some(origin)
        } else {
            None
        };
        let path = req.uri().path();
        if let Some(r) =
            relay.filter(|_| path.starts_with("/api/trade/") || path.starts_with("/api/market/"))
        {
            if !relay_allowed(&req, lan_origin.as_deref().unwrap_or(&self.config.public_origin)) {
                return Ok(crate::trade_http::secure_error(403, "远程入口校验失败"));
            }
            return Ok(r.trade.serve(req, peer, local).await);
        }
        let relay = relay.is_some();
        let mut req = req.map(BodyExt::boxed_unsync);
        if lan_tls {
            // Keep operator sessions out of the public chart worker.
            req.headers_mut().remove(hyper::header::COOKIE);
        }
        let path = req.uri().path();
        if std::env::var_os("NAS_MARKET_SNAPSHOT_DATE").is_some()
            && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        {
            return Ok(response(
                StatusCode::FORBIDDEN,
                "application/json",
                r#"{"detail":"离线快照禁止写入"}"#,
            ));
        }
        if path == "/api/stream" && req.headers().contains_key(UPGRADE) {
            let trusted = self.trusted(&req);
            return Ok(crate::chart_stream::upgrade(&mut req, &self.socket, trusted).await);
        }
        if path.starts_with("/assets/")
            && matches!(*req.method(), Method::GET | Method::HEAD)
            && !req.headers().contains_key(UPGRADE)
        {
            match self.access(&req) {
                Some(Access::Allow) => {
                    let chart = self.clone();
                    let path = path.to_owned();
                    let method = req.method().clone();
                    let headers = req.headers().clone();
                    if let Ok(Some(res)) = tokio::task::spawn_blocking(move || {
                        crate::static_files::asset(
                            &chart.config.index,
                            &path,
                            &method,
                            &headers,
                            &chart.config.js_mime,
                        )
                    })
                    .await
                    {
                        return Ok(res);
                    }
                }
                Some(Access::Denied(code, detail)) => {
                    return Ok(response(
                        StatusCode::from_u16(code).unwrap(),
                        "application/json",
                        serde_json::json!({"detail":detail}).to_string(),
                    ))
                }
                _ => {}
            }
        }
        if !req.headers().contains_key(UPGRADE) {
            let search = path == "/api/symbols/search";
            let names = path == "/api/symbols/names";
            let local_history = self.config.chart_cache.is_some()
                && matches!(path, "/api/bars/window" | "/api/bars/older" | "/api/bars" | "/api/indicators" | "/api/opening-range" | crate::chart_fibonacci::PATH);
            if (search || names || local_history) && req.method() == Method::GET
                && matches!(self.access(&req), Some(Access::Allow))
            {
                let chart = self.clone();
                let endpoint = path.to_owned();
                let query = req.uri().query().unwrap_or("").to_owned();
                if let Ok(Some(res)) = tokio::task::spawn_blocking(move || {
                    let feed = chart.config.scanner.scanner_feed.as_deref();
                    if names {
                        // Fresh OpenD names and cache-only reads require no provider call.
                        // Incomplete batches continue to the authenticated market worker.
                        crate::symbol_names::read(&chart.config.database, &chart.config.scanner.watch_sources, &query)
                    } else if search {
                        chart.directory.read(&chart.config.database, &chart.socket, feed, &query)
                    } else {
                        chart.config.chart_cache.as_ref()?.read(
                            &chart.config.database, &endpoint, feed?, &query, crate::trade_http::now()
                        )
                    }
                }).await {
                    return Ok(res);
                }
            }
            if path.starts_with("/api/market-analysis/") && matches!(self.access(&req), Some(Access::Allow)) {
                if let Some(reply) = crate::analysis_http::serve(&mut req, &self.socket, false).await {
                    return Ok(reply);
                }
            }
            let path = req.uri().path();
            let canonical_ok = !crate::canonical_reads::target(path) || crate::canonical_reads::eligible(&req);
            if let Some(route) = canonical_ok.then(|| crate::scanner_worker::Route::parse(
                req.method(), path, req.uri().query().unwrap_or(""),
            )).flatten() {
                match self.access(&req) {
                    Some(Access::Allow) => {
                        if let Some(res) = route.serve(&self.config.database, &self.socket, &mut req, self.config.scanner.scanner_feed.as_deref()).await {
                            return Ok(res);
                        }
                    }
                    Some(Access::Denied(code, detail)) => {
                        crate::canonical_reads::observe(req.uri().path(), crate::canonical_reads::Outcome::AuthRejected);
                        return Ok(response(
                            StatusCode::from_u16(code).unwrap(),
                            "application/json",
                            serde_json::json!({"detail":detail}).to_string(),
                        ));
                    }
                    _ => {}
                }
            }
            let path = req.uri().path();
            if let Some(route) = crate::drawing_routes::Route::parse(req.method(), path) {
                if matches!(self.access(&req), Some(Access::Drawing)) {
                    if let Some(res) = route.serve(&self.config.database, &mut req).await {
                        return Ok(res);
                    }
                }
            }
        }
        let path = req.uri().path();
        let setting = path
            .strip_prefix("/api/settings/")
            .and_then(|key| Some((key.to_owned(), nas_market_settings::key_kind(key)?)));
        let schema = path == "/openapi.json"
            && matches!(*req.method(), Method::GET | Method::HEAD)
            && self.config.schema.is_some();
        let entry = matches!(path, "/" | "/chart" | "/trade");
        let analysis = crate::analysis_read::Read::parse(&req, "/api/market-analysis");
        let cache_status = path == "/api/cache/status" && req.method() == Method::GET;
        let trading_config = path == "/api/trading-config" && req.method() == Method::GET;
        let scanner = scanner::Route::parse(req.method(), path)
            .filter(|route| !route.needs_body() || small_json(&req));
        if !req.headers().contains_key(UPGRADE)
            && (schema
                || analysis.is_some()
                || cache_status
                || trading_config
                || scanner.is_some()
                || (setting.is_some() || entry)
                    && matches!(req.method(), &Method::GET | &Method::PUT))
        {
            match (self.access(&req), scanner) {
                (Some(Access::Denied(code, detail)), _) => {
                    return Ok(response(
                        StatusCode::from_u16(code).unwrap(),
                        "application/json",
                        serde_json::json!({"detail":detail}).to_string(),
                    ))
                }
                (Some(Access::Allow), None) if schema => {
                    return Ok(response(
                        StatusCode::OK,
                        "application/json",
                        self.config.schema.as_ref().unwrap().clone(),
                    ));
                }
                (Some(Access::Allow), None) if analysis.is_some() => {
                    let chart = self.clone();
                    if let Ok(Some(res)) = tokio::task::spawn_blocking(move || {
                        analysis?.read(&chart.config.database, true)
                    })
                    .await
                    {
                        return Ok(res);
                    }
                }
                (Some(Access::Allow), None) if cache_status => {
                    if let Some(retention) = self.config.cache_retention {
                        let chart = self.clone();
                        let query = req.uri().query().unwrap_or("").to_owned();
                        if let Ok(Some(res)) = tokio::task::spawn_blocking(move || {
                            crate::cache_status::read(
                                &chart.config.database, &query, retention,
                                chart.config.scanner.scanner_feed.as_deref(),
                            )
                        })
                        .await
                        {
                            return Ok(res);
                        }
                    }
                }
                (Some(Access::Allow), None) if trading_config => {
                    if let Some(res) = self.trading_config(&req) {
                        return Ok(res);
                    }
                }
                (Some(Access::Allow), Some(route)) => {
                    let chart = self.clone();
                    let credential = req.headers().get("authorization").map(|v| {
                        v.as_bytes()
                            .iter()
                            .copied()
                            .map(char::from)
                            .collect::<String>()
                    });
                    let body = if route.needs_body() {
                        let incoming = std::mem::replace(req.body_mut(), full(Bytes::new()));
                        let Ok(body) = incoming.collect().await else {
                            return Ok(response(
                                StatusCode::BAD_REQUEST,
                                "application/json",
                                r#"{"detail":"There was an error parsing the body"}"#,
                            ));
                        };
                        let bytes = body.to_bytes();
                        *req.body_mut() = full(bytes.clone());
                        Some(bytes)
                    } else {
                        None
                    };
                    let query = req.uri().query().unwrap_or("").to_owned();
                    match tokio::task::spawn_blocking(move || {
                        let result = route.handle(
                            &chart.config.database,
                            credential.as_deref(),
                            &query,
                            &chart.config.public_origin,
                            &chart.config.scanner,
                            body.as_deref(),
                        );
                        if route.archive_sync() {
                            if let Some(Ok(reply)) = &result {
                                crate::archive_status::notify(&chart.socket, reply);
                            }
                        }
                        result
                    })
                    .await
                    {
                        Ok(Some(Ok(reply))) => {
                            let mut res = response(
                                StatusCode::from_u16(reply.code).unwrap(),
                                "application/json",
                                reply.json,
                            );
                            if reply.code == 401 {
                                res.headers_mut().insert(
                                    hyper::header::WWW_AUTHENTICATE,
                                    HeaderValue::from_static("Bearer"),
                                );
                            }
                            return Ok(res);
                        }
                        Ok(None) => {}
                        _ => {
                            return Ok(response(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "text/plain; charset=utf-8",
                                "Internal Server Error",
                            ))
                        }
                    }
                }
                (Some(Access::Allow), None) if req.method() == Method::GET => {
                    let query = public_settings::query(req.uri().query().unwrap_or(""));
                    let chart = self.clone();
                    if let Ok(Some(res)) = tokio::task::spawn_blocking(move || match setting {
                        Some((key, kind)) => chart.setting(&key, kind, query?),
                        None => chart.entry(relay, lan_tls),
                    })
                    .await
                    {
                        return Ok(res);
                    }
                }
                (Some(Access::Allow), None) if req.method() == Method::PUT => {
                    if let Some((key, kind)) = setting {
                        match self.write(req, key, kind).await {
                            Ok(res) => return Ok(res),
                            Err(original) => req = original,
                        }
                    }
                }
                _ => {}
            }
        }
        crate::canonical_reads::compatibility(req.uri().path());
        Ok(proxy(&self.socket, &self.metadata, req, peer, local)
            .await
            .unwrap_or_else(|_| {
                response(
                    StatusCode::BAD_GATEWAY,
                    "application/json",
                    r#"{"detail":"行情服务暂不可用"}"#,
                )
            }))
    }
}

pub(crate) async fn proxy(
    socket: &Path,
    header: &HeaderName,
    mut req: Request<Body>,
    peer: SocketAddr,
    local: SocketAddr,
) -> Result<Response<Body>, Box<dyn std::error::Error + Send + Sync>> {
    let stream = UnixStream::connect(socket).await?;
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(async move {
        let _ = conn.with_upgrades().await;
    });
    let metadata = format!(
        "{} {} {} {}",
        peer.ip(),
        peer.port(),
        local.ip(),
        local.port()
    );
    req.headers_mut()
        .insert(header, HeaderValue::from_str(&metadata)?);
    let upgrade = req
        .headers()
        .contains_key(UPGRADE)
        .then(|| hyper::upgrade::on(&mut req));
    let mut res = sender.send_request(req).await?;
    if res.status() == StatusCode::SWITCHING_PROTOCOLS {
        if let Some(client) = upgrade {
            let worker = hyper::upgrade::on(&mut res);
            tokio::spawn(async move {
                if let Ok((client, worker)) = tokio::try_join!(client, worker) {
                    let _ = tokio::io::copy_bidirectional(
                        &mut TokioIo::new(client),
                        &mut TokioIo::new(worker),
                    )
                    .await;
                }
            });
        }
    }
    Ok(res.map(BodyExt::boxed_unsync))
}

// Accept only the configured authority on a directly negotiated TLS socket.
fn lan_chart_origin<B>(lan: &str, req: &Request<B>) -> Option<String> {
    let host = lan.strip_prefix("https://")?.strip_suffix(":8443")?;
    let authority = format!("{host}:8088");
    let mut hosts = req.headers().get_all("host").iter();
    if hosts.next()?.as_bytes() != authority.as_bytes() || hosts.next().is_some() {
        return None;
    }
    Some(format!("https://{authority}"))
}

struct Relay {
    peer: std::net::IpAddr,
    trade: Arc<crate::trade_http::Trade>,
}

// The TCP peer is checked before reaching this function. Never infer trust
// from Host or X-Forwarded-For. Browser writes and upgrades require Origin.
fn relay_allowed<B>(req: &Request<B>, origin: &str) -> bool {
    let headers = req.headers();
    let exact = |name: &str| {
        let mut values = headers.get_all(name).iter();
        values
            .next()
            .is_some_and(|v| v.as_bytes() == origin.as_bytes())
            && values.next().is_none()
    };
    if !origin.starts_with("https://")
        || headers
            .get("sec-fetch-site")
            .is_some_and(|v| v != "same-origin")
    {
        return false;
    }
    if headers.contains_key("origin") {
        return exact("origin");
    }
    matches!(*req.method(), Method::GET | Method::HEAD)
        && !headers.contains_key(UPGRADE)
        && exact("x-market-relay")
}

enum ListenerApp {
    Market(Arc<Chart>),
    Trade(Arc<crate::trade_http::Trade>),
}

async fn connection(
    client: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    state: Arc<ListenerApp>,
    lan_tls: bool,
    peer: SocketAddr,
    local: SocketAddr,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut builder = hyper::server::conn::http1::Builder::new();
    // Match the public Granian HTTP/1 header timeout and request buffer.
    builder
        .timer(TokioTimer::new())
        .max_buf_size(8192 + 4096 * 100);
    let service = service_fn(move |req| {
        let state = Arc::clone(&state);
        async move {
            match state.as_ref() {
                ListenerApp::Market(chart) => chart.clone().serve(req, peer, local, lan_tls).await,
                ListenerApp::Trade(trade) => Ok(trade.serve(req, peer, local).await),
            }
        }
    });
    let conn = builder
        .serve_connection(TokioIo::new(client), service)
        .with_upgrades();
    tokio::pin!(conn);
    tokio::select! {
        _ = &mut conn => {}
        _ = shutdown.changed() => {
            conn.as_mut().graceful_shutdown();
            let _ = conn.await;
        }
    }
}

async fn listen(trading: bool, local_port: Option<u16>) -> io::Result<u8> {
    let socket = env::var_os("NAS_MARKET_UPSTREAM_SOCKET")
        .map(PathBuf::from)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "missing private application socket",
            )
        })?;
    while !socket.exists() {
        if super::STOP.load(Ordering::Relaxed) {
            return Ok(0);
        }
        tokio::time::sleep(super::POLL).await;
    }
    let (app, tls, port) = if trading {
        let tls = crate::trade_http::tls()?;
        (
            ListenerApp::Trade(Arc::new(crate::trade_http::Trade::load(socket.clone())?)),
            Some(tls),
            8443,
        )
    } else {
        (
            ListenerApp::Market(Arc::new(Chart::load(socket.clone())?)),
            None,
            8000,
        )
    };
    if let (ListenerApp::Trade(trade), Some(peer)) = (&app, env::var_os("MARKET_RELAY_PEER")) {
        let peer = peer
            .to_string_lossy()
            .parse::<std::net::Ipv4Addr>()
            .map_err(io::Error::other)?;
        if !peer.is_private() {
            return Err(io::Error::other(
                "relay requires a private Docker gateway address",
            ));
        }
        let chart_socket = socket.with_file_name("chart.sock");
        while !chart_socket.exists() {
            if super::STOP.load(Ordering::Relaxed) {
                return Ok(0);
            }
            tokio::time::sleep(super::POLL).await;
        }
        let mut chart = Chart::load(chart_socket)?;
        if !chart.config.public_origin.starts_with("https://") {
            return Err(io::Error::other("relay requires PUBLIC_TRADING_URL"));
        }
        chart.relay = Some(Relay {
            peer: peer.into(),
            trade: Arc::clone(trade),
        });
        let (code, _) = tokio::try_join!(
            bind(app, tls.clone(), port, None),
            bind(ListenerApp::Market(Arc::new(chart)), tls, 8000, None)
        )?;
        return Ok(code);
    }
    bind(app, tls, port, local_port).await
}

async fn bind(
    app: ListenerApp,
    tls: Option<tokio_rustls::TlsAcceptor>,
    port: u16,
    local_port: Option<u16>,
) -> io::Result<u8> {
    let app = Arc::new(app);
    let address = match local_port {
        Some(local) => ("127.0.0.1", local),
        None => ("0.0.0.0", port),
    };
    let listener = TcpListener::bind(address).await?;
    let (stop, _) = watch::channel(false);
    let mut connections = JoinSet::new();
    let mut timer = tokio::time::interval(super::POLL);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (client,peer) = accepted?;
                let local = client.local_addr()?;
                let app=Arc::clone(&app);
                let mut shutdown=stop.subscribe();
                let tls=tls.clone();
                connections.spawn(async move {
                    // Only the combined chart listener accepts both protocols.
                    // The trading listener always requires a TLS handshake.
                    let chart = matches!(app.as_ref(), ListenerApp::Market(_));
                    if chart && tls.is_some() {
                        let mut first = [0u8; 1];
                        tokio::select! {
                            result = tokio::time::timeout(std::time::Duration::from_secs(10), client.peek(&mut first)) => { if !matches!(result, Ok(Ok(1))) {return;} },
                            _ = shutdown.changed() => return,
                        }
                        if first[0] != 0x16 {
                            connection(client,app,false,peer,local,shutdown).await;
                            return;
                        }
                    }
                    if let Some(tls)=tls {
                        let stream=tokio::select! {
                            stream=tls.accept(client) => stream,
                            _=shutdown.changed() => return,
                        };
                        if let Ok(stream)=stream { connection(stream,app,chart,peer,local,shutdown).await; }
                    } else {
                        connection(client,app,false,peer,local,shutdown).await;
                    }
                });
            }
            _ = timer.tick() => if super::STOP.load(Ordering::Relaxed) {break;},
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
    drop(listener);
    stop.send_replace(true);
    while connections.join_next().await.is_some() {}
    Ok(0)
}

pub fn run(trading: bool, local_port: Option<u16>) -> io::Result<u8> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(listen(trading, local_port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::client::conn::http1::SendRequest;
    use hyper::header::{COOKIE, SET_COOKIE};
    use tokio::net::{TcpStream, UnixListener};

    #[test]
    fn tls_chart_requires_the_configured_host() {
        let req = Request::get("/chart").header("host", "nas:8088").body(()).unwrap();
        assert_eq!(lan_chart_origin("https://nas:8443", &req).as_deref(), Some("https://nas:8088"));
        assert!(lan_chart_origin("https://other:8443", &req).is_none());
        assert!(lan_chart_origin("", &req).is_none());
    }

    #[test]
    fn relay_checks_request_origin() {
        let o = "https://example.test";
        let get = Request::get("/api/trade/auth").header("x-market-relay", o);
        assert!(relay_allowed(&get.body(()).unwrap(), o));
        for method in ["POST", "PUT", "DELETE", "PATCH"] {
            let write = || {
                Request::builder()
                    .method(method)
                    .header("x-market-relay", o)
            };
            assert!(!relay_allowed(&write().body(()).unwrap(), o));
            assert!(!relay_allowed(
                &write()
                    .header("origin", "http://example.test")
                    .body(())
                    .unwrap(),
                o
            ));
            assert!(!relay_allowed(
                &write()
                    .header("origin", o)
                    .header("origin", o)
                    .body(())
                    .unwrap(),
                o
            ));
            assert!(relay_allowed(
                &write().header("origin", o).body(()).unwrap(),
                o
            ));
        }
        assert!(!relay_allowed(
            &Request::get("/")
                .header("upgrade", "websocket")
                .header("x-market-relay", o)
                .body(())
                .unwrap(),
            o
        ));
        assert!(!relay_allowed(
            &Request::get("/")
                .header("origin", o)
                .header("sec-fetch-site", "cross-site")
                .body(())
                .unwrap(),
            o
        ));
    }

    async fn fixture(root: &Path) -> (SendRequest<Full<Bytes>>, watch::Sender<bool>, String) {
        fixture_with_feed(root, "fixture-feed").await
    }

    async fn fixture_with_feed(root: &Path, feed: &str) -> (SendRequest<Full<Bytes>>, watch::Sender<bool>, String) {
        let config = Config {
            index: root.join("index.html"),
            database: root.join("market.db"),
            lan_origin: "https://example.test".into(),
            public_origin: String::new(),
            peer_header: "x-private-fixture".into(),
            schema: Some(r#"{"info":"fixture"}"#.into()),
            js_mime: "text/javascript".into(),
            cache_retention: Some([30, 1825, 3650]),
            chart_cache: None,
            scanner: scanner::Sources {
                archive_provider: Some(crate::archive_status::Provider { source: "opend".into(), enabled: true, interval_seconds: 300 }),
                scanner_feed: Some(feed.into()),
                scanner_market_menu: Some(r#"{"markets":["CN","US"]}"#.into()),
                watch_sources: [
                    ("US".into(), [Some("disabled".into()), Some("disabled".into())]),
                    ("CN".into(), [Some("disabled".into()), Some("opend".into())]),
                ].into(),
            },
        };
        let state = Chart {
            directory: Default::default(),
            socket: root.join("chart.sock"),
            metadata: HeaderName::from_static("x-private-fixture"),
            relay: None,
            trusted_header: "x-user".into(),
            config,
        };
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let local = listener.local_addr().unwrap();
        let client = TcpStream::connect(local).await.unwrap();
        let (server, peer) = listener.accept().await.unwrap();
        let (stop, shutdown) = watch::channel(false);
        tokio::spawn(connection(
            server,
            Arc::new(ListenerApp::Market(Arc::new(state))),
            false,
            peer,
            local,
            shutdown,
        ));
        let (sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(client))
            .await
            .unwrap();
        tokio::spawn(conn);
        let physical = format!("127.0.0.1 {} 127.0.0.1 {}", peer.port(), local.port());
        (sender, stop, physical)
    }

    #[tokio::test]
    async fn symbol_names_refresh_only_after_authorization_and_cache_miss() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("market.db");
        nas_market_history::lifecycle::initialize(&path).unwrap();
        rusqlite::Connection::open(&path).unwrap().execute_batch(
            "INSERT INTO symbol_names VALUES ('SH.600000','old',0);"
        ).unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        let worker = UnixListener::bind(dir.path().join("scanner.sock")).unwrap();
        let refresh = async {
            let (mut conn, _) = worker.accept().await.unwrap();
            let mut data = vec![0;conn.read_u32().await.unwrap() as usize];
            conn.read_exact(&mut data).await.unwrap();
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&data).unwrap(),
                serde_json::json!(["symbol_names",["SH.600000",false]]));
            conn.write_u16(200).await.unwrap();
            conn.write_all(br#"{"names":{"SH.600000":"fresh"}}"#).await.unwrap();
        };
        let browser = async {
            for (operator, query, status, name) in [
                (false, "", 401, ""),
                (true, "&prefer_cache=true", 200, "old"),
                (true, "", 200, "fresh"),
            ] {
                let mut req = Request::get(format!("/api/symbols/names?symbols=SH.600000{query}"));
                if operator {req = req.header("x-user", "operator");}
                let res = client.send_request(req.body(Full::new(Bytes::new())).unwrap()).await.unwrap();
                assert_eq!(res.status(),status);
                let data = res.collect().await.unwrap().to_bytes();
                if operator {
                    let out: serde_json::Value = serde_json::from_slice(&data).unwrap();
                    assert_eq!(out["names"]["SH.600000"],name);
                    if !query.is_empty() {assert_eq!(out["missing"][0],"SH.600000");}
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(4), async {
            tokio::join!(refresh, browser);
        }).await.unwrap();
    }

    #[tokio::test]
    async fn fresh_radar_and_calendar_require_access_but_no_worker() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        use nas_market_storage::radar;
        db.execute(radar::CREATE, []).unwrap();
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 3).unwrap();
        let (first, end) = radar::calendar_window(day, "5m").unwrap();
        let calendar = radar::calendar_key("CN", first, end);
        for (key, body) in [
            ("catalog:CN:industry", r#"{"source":"OpenD 板块目录","rows":[{"symbol":"SH.BK1","name":"行业"}]}"#),
            (&calendar, r#"{"days":{"2026-11-03":"WHOLE"}}"#),
        ] {
            db.execute(radar::SAVE, rusqlite::params![key, crate::trade_http::now(), body]).unwrap();
        }
        let feed = r#"{"CN":{"catalog":"opend","trading_days":"opend"},"US":{"catalog":"opend"}}"#;
        let (mut client, _stop, _) = fixture_with_feed(dir.path(), feed).await;
        let catalog = "/api/radar/catalog";
        for (path, authenticated, expected) in [
            (catalog, false, 401),
            ("/api/v1/sectors", true, 401),
            (catalog, true, 200),
            ("/api/radar/catalog?market=US&kind=etf", true, 200),
            ("/api/chart/time-grid?symbol=SH.600000&period=5m&mode=regular&day=2026-11-03", true, 200),
        ] {
            let mut req = Request::get(path);
            if authenticated { req = req.header("x-user", "operator"); }
            let res = client.send_request(req.body(Full::new(Bytes::new())).unwrap()).await.unwrap();
            assert_eq!(res.status(), expected, "{path}");
            let data: serde_json::Value = serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
            if expected == 200 {
                if path.contains("time-grid") {
                    assert_eq!(data["times"].as_array().unwrap().len(), 48);
                } else {
                    assert_eq!(data["provider"], "opend");
                    assert_eq!(data["stale"], false);
                    assert_eq!(data["rows"].as_array().unwrap().len(), if path == catalog {1} else {11});
                }
            }
        }
    }

    #[tokio::test]
    async fn local_market_directory_and_scoped_cache_without_worker() {
        async fn get(client: &mut SendRequest<Full<Bytes>>, path: &str) -> serde_json::Value {
            let req = Request::get(path).header("x-user","operator").body(Full::new(Bytes::new())).unwrap();
            let response = client.send_request(req).await.unwrap();
            assert_eq!(response.status(), 200);
            serde_json::from_slice(&response.collect().await.unwrap().to_bytes()).unwrap()
        }

        let dir = tempfile::tempdir().unwrap();
        let db_file = dir.path().join("market.db");
        nas_market_history::lifecycle::initialize(&db_file).unwrap();
        let db = rusqlite::Connection::open(&db_file).unwrap();
        db.execute_batch("
            INSERT INTO symbol_names VALUES ('SH.560780','半导体设备ETF',0),('SZ.159516','半导体设备ETF国泰',0);
            INSERT INTO symbol_kinds VALUES ('SH.560780','etf'),('SZ.159516','inactive');
            INSERT INTO bars(scope,symbol,period,mode,time) VALUES
              ('opend/none/stable','US.SPY','5m','all',10),
              ('opend/none/stable','US.SPY','120m','all',20),
              ('opend/none/hours2-end-stable','US.SPY','120m','all',30),
              ('opend/none/hours2-start-stable','US.SPY','120m','all',40),
              ('opend/qfq/2021-01-01','US.SPY','5m','all',50);
        ").unwrap();
        let socket = dir.path().join("chart.sock");
        nas_market_storage::directory::publish(&socket,&["symbol_directory.SH.ETF".into()]).unwrap();
        let feed = r#"{"CN":{"search_symbols":"opend"},"US":{"history":"opend","adjustment":"none"}}"#;
        let (mut client, _stop, _) = fixture_with_feed(dir.path(),feed).await;
        let path = "/api/symbols/search?market=CN&q=ETF";
        let req = Request::get(path).body(Full::new(Bytes::new())).unwrap();
        assert_eq!(client.send_request(req).await.unwrap().status(),401);
        let found = get(&mut client,path).await;
        assert_eq!(found["refreshing"],true);
        assert_eq!(found["results"],serde_json::json!([{"symbol":"SH.560780","name":"半导体设备ETF","kind":"etf"}]));
        db.execute_batch("UPDATE symbol_names SET name='新名称ETF'; INSERT INTO settings VALUES ('symbol_directory.SH.ETF','1');").unwrap();
        nas_market_storage::directory::publish(&socket,&[]).unwrap();
        let found = get(&mut client,path).await;
        assert_eq!(found["results"][0]["name"],"新名称ETF");
        assert_eq!(found["refreshing"],false);
        assert_eq!(found["stale"],true);
        let stats = get(&mut client,"/api/cache/status?symbol=us.spy").await;
        assert_eq!(stats["total_bars"],5);
        let series = stats["series"].as_array().unwrap();
        assert_eq!(series.len(),2);
        assert_eq!(series[0]["oldest"],10);
        let start = std::env::var("OPENING_RANGE_BAR_LABEL").as_deref()==Ok("start");
        assert_eq!(series[1]["oldest"],if start {40} else {30});
    }

    #[tokio::test]
    async fn native_reads_work_with_no_upstream_and_preserve_authorization() {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join("index.html"),
            "<html lang='zh'>\r\n</html>",
        )
        .unwrap();
        fs::create_dir(root.path().join("assets")).unwrap();
        fs::write(root.path().join("assets/fixture.js"), "test").unwrap();
        let database = root.path().join("market.db");
        let db = rusqlite::Connection::open(&database).unwrap();
        db.execute(
            "CREATE TABLE settings (key TEXT PRIMARY KEY,value TEXT)",
            [],
        )
        .unwrap();
        db.execute("CREATE TABLE bars (time INTEGER)", []).unwrap();
        db.execute("INSERT INTO bars VALUES (1), (2), (3)", [])
            .unwrap();
        let (mut client, _stop, _) = fixture(root.path()).await;
        let req = Request::get("/api/cache/status")
            .header("x-user", "operator")
            .body(Full::new(Bytes::new()))
            .unwrap();
        let res = client.send_request(req).await.unwrap();
        assert_eq!(res.status(), 200);
        let totals: serde_json::Value =
            serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(totals["total_bars"], 3);
        assert!(totals["bytes"].as_u64().unwrap() > 0);
        assert_eq!(totals["intraday_retention_days"], 30);
        assert_eq!(totals["daily_retention_days"], 1825);
        assert_eq!(totals["long_retention_days"], 3650);
        assert_eq!(totals["series"], serde_json::json!([]));
        for (path, user, status, cache, content) in [
            ("/api/cache/status", "", 401, "", r#"{"detail":"登录后访问"}"#),
            ("/api/cache/status?symbol=bad", "operator", 400, "", r#"{"detail":"股票代码无效"}"#),
            ("/api/symbols/names?symbols=US.SPY", "", 401, "", r#"{"detail":"登录后访问"}"#),
            ("/api/symbols/names?symbols=us.spy,US.SPY", "operator", 200, "", r#"{"names":{},"missing":["US.SPY"]}"#),
            ("/api/symbols/names?symbols=BAD", "operator", 400, "", r#"{"detail":"股票代码无效，单次最多一百只"}"#),
            ("/openapi.json", "", 401, "", r#"{"detail":"登录后访问"}"#),
            ("/openapi.json", "operator", 200, "", r#"{"info":"fixture"}"#),
            ("/assets/fixture.js", "", 401, "", r#"{"detail":"登录后访问"}"#),
            ("/assets/fixture.js", "operator", 200, "", "test"),
            ("/chart?q=1", "", 401, "", r#"{"detail":"登录后访问"}"#),
            ("/trade", "operator", 200, "no-store, max-age=0", "<html data-market-entry=\"public\" data-lan-origin=\"https://example.test\" data-public-origin=\"\" lang='zh'>\n</html>"),
            ("/api/scanner/push-profiles", "operator", 200, "", r#"{"items":[]}"#),
            ("/api/scanner/watchlists?market=US", "operator", 200, "", r#"{"groups":[],"names":{}}"#),
            ("/api/settings/theme", "operator", 200, "no-store", r#"{"value":null}"#),
            ("/api/settings/theme?since=abc", "operator", 502, "", r#"{"detail":"行情服务暂不可用"}"#),
        ] {
            let req = Request::get(path).header("x-user",user).body(Full::new(Bytes::new())).unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), status);
            assert_eq!(res.headers().get(CACHE_CONTROL).map_or("", |v| v.to_str().unwrap()),cache);
            assert_eq!(res.collect().await.unwrap().to_bytes(),content);
        }
        let req = Request::get("/api/market-analysis?symbol=SH.600000&period=240m")
            .header("x-user", "operator")
            .body(Full::new(Bytes::new()))
            .unwrap();
        let res = client.send_request(req).await.unwrap();
        assert_eq!(res.status(), 200);
        let menu: serde_json::Value =
            serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(menu["higher"], serde_json::json!(["1w", "1mo"]));
        let req = Request::get("/api/market-analysis/archive")
            .header("x-user", "operator")
            .header("x-analysis-archive", "a".repeat(64))
            .body(Full::new(Bytes::new()))
            .unwrap();
        let res = client.send_request(req).await.unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()[CACHE_CONTROL], "private, no-store");
        assert_eq!(
            res.into_body().collect().await.unwrap().to_bytes(),
            r#"{"reports":[],"next":null}"#
        );
        for (host, url) in [
            ("EXAMPLE.test:7443", Some("https://example.test/trade")),
            ("other.test", None),
        ] {
            let req = Request::get("/api/trading-config")
                .header("host", host)
                .header("x-user", "operator")
                .body(Full::new(Bytes::new()))
                .unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(
                res.collect().await.unwrap().to_bytes(),
                serde_json::json!({"url":url}).to_string()
            );
        }
        for (value, expected) in [
            (r#""dark""#, 200),
            (r#""light""#, 200),
            (r#"{"old":1}"#, 200),
            ("invalid", 502),
        ] {
            db.execute("INSERT OR REPLACE INTO settings VALUES('theme',?)", [value])
                .unwrap();
            let req = Request::get("/api/settings/theme")
                .header("x-user", "operator")
                .body(Full::new(Bytes::new()))
                .unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), expected);
            let body = res.collect().await.unwrap().to_bytes();
            if expected == 200 {
                assert_eq!(body, format!("{{\"value\":{value}}}"));
            }
        }
    }

    #[tokio::test]
    async fn settings_writes_persist_without_an_asgi_worker() {
        let root = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(root.path().join("market.db")).unwrap();
        db.execute(
            "CREATE TABLE settings (key TEXT PRIMARY KEY,value TEXT)",
            [],
        )
        .unwrap();
        let (mut client, _stop, _) = fixture(root.path()).await;
        for (key, body, status, expected) in [
            (
                "theme",
                r#"{"value":"light","initialize":true}"#,
                200,
                r#"{"value":"light"}"#,
            ),
            (
                "theme",
                r#"{"value":"dark","initialize":true}"#,
                200,
                r#"{"value":"light"}"#,
            ),
            (
                "theme",
                r#"{"value":"blue"}"#,
                422,
                r#"{"detail":"主题须为 dark 或 light"}"#,
            ),
            (
                "templates",
                r#"{"value":{"中":1e-5}}"#,
                200,
                r#"{"ok":true}"#,
            ),
            (
                "depth-US.AAPL",
                r#"{"value":{"count":3,"qty":1,"amount":2,"cached":false,"enabled":true,"extra":0}}"#,
                200,
                r#"{"ok":true}"#,
            ),
        ] {
            let req = Request::put(format!("/api/settings/{key}"))
                .header("x-user", "operator")
                .header("content-type", "application/json")
                .body(Full::new(Bytes::from(body)))
                .unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), status);
            assert_eq!(res.collect().await.unwrap().to_bytes(), expected);
        }
        for (key, expected) in [
            ("theme", r#""light""#),
            ("templates", r#"{"\u4e2d": 1e-05}"#),
            (
                "depth-US.AAPL",
                r#"{"enabled": true, "cached": false, "amount": 2, "qty": 1, "count": 3}"#,
            ),
        ] {
            let cell: String = db
                .query_row("SELECT value FROM settings WHERE key=?", [key], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(cell, expected);
        }
    }

    #[tokio::test]
    async fn drawing_changes_and_browser_conflicts_work_without_a_worker() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        db.execute(
            "CREATE TABLE settings (key TEXT PRIMARY KEY,value TEXT)",
            [],
        )
        .unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        for (body, conflict) in [
            (r#"{"value":{"drawings":{"US.SPY:1m":[42]},"drawingFolders":{"US.SPY":[{"id":"a","name":"test","keys":[]}]}}}"#, false),
            (
                r#"{"drawing_revision":0,"value":{"layout":"updated"}}"#,
                true,
            ),
        ] {
            let req = Request::put("/api/settings/workspace")
                .header("x-user", "operator")
                .header("content-type", "application/json")
                .body(Full::new(Bytes::from(body)))
                .unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), 200);
            let body: serde_json::Value =
                serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
            assert_eq!(body["drawing_revision"], 1);
            assert_eq!(body["drawings_conflict"], conflict);
            assert_eq!(body["value"]["markets"]["US"]["drawingFolders"]["US.SPY"][0]["id"], "a");
            assert_eq!(
                body["value"]["markets"]["US"]["drawings"]["US.SPY:1m"][0]["price"],
                42
            );
        }
        let req = Request::get("/api/settings/workspace?drawings_only=true&since=-1")
            .header("x-user", "operator")
            .body(Full::new(Bytes::new()))
            .unwrap();
        let res = client.send_request(req).await.unwrap();
        assert_eq!(res.status(), 200);
        let body: serde_json::Value =
            serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(body["value"]["markets"]["US"]["drawingFolders"]["US.SPY"][0]["id"], "a");
        assert_eq!(
            body["value"]["markets"]["US"]["drawings"]["US.SPY:1m"][0]["id"],
            "horizontal-US.SPY:1m-0"
        );
    }

    #[tokio::test]
    async fn drawing_clients_share_the_browser_revision_without_a_worker() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        db.execute(
            "CREATE TABLE settings (key TEXT PRIMARY KEY,value TEXT)",
            [],
        )
        .unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        let token = crate::drawing_routes::token(&dir.path().join("market.db")).unwrap();
        let auth = format!("Bearer {token}");
        for (method, path, body, rev, status) in [
            (
                "POST",
                "objects",
                r#"{"kind":"horizontal","symbol":"US.SPY","period":"5m","id":"test","price":3}"#,
                "0",
                201,
            ),
            (
                "PATCH",
                "objects/test?kind=horizontal&symbol=US.SPY&period=5m",
                r#"{"visible":false}"#,
                "0",
                409,
            ),
            (
                "PATCH",
                "objects/test?kind=horizontal&symbol=US.SPY&period=5m",
                r#"{"visible":false}"#,
                "1",
                200,
            ),
            (
                "PUT",
                "visibility",
                r#"{"symbol":"US.SPY","period":"5m","hidden":true}"#,
                "2",
                200,
            ),
            ("GET", "objects?symbol=US.SPY", "", "", 200),
            (
                "DELETE",
                "objects/test?kind=horizontal&symbol=US.SPY&period=5m",
                "",
                "3",
                200,
            ),
        ] {
            let req = Request::builder()
                .method(method)
                .uri(format!("/api/drawings/{path}"))
                .header("content-type", "application/json")
                .header("authorization", auth.as_str())
                .header("if-match", rev)
                .body(Full::new(Bytes::from(body)))
                .unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), status, "{method} {path}");
            let data: serde_json::Value =
                serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
            if method == "GET" {
                assert_eq!(data["objects"][0]["visible"], false);
                assert_eq!(data["visibility"]["US"]["US.SPY:5m"], true);
                assert_eq!(data["revision"], 3);
            }
        }
        let req = Request::get("/api/settings/workspace?drawings_only=true&since=4")
            .header("x-user", "operator")
            .body(Full::new(Bytes::new()))
            .unwrap();
        let res = client.send_request(req).await.unwrap();
        assert_eq!(
            res.collect().await.unwrap().to_bytes(),
            r#"{"drawing_revision":4,"changed":false}"#
        );
    }

    #[tokio::test]
    async fn review_dashboard_and_scoped_reads_work_without_a_worker() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        db.execute_batch("CREATE TABLE scan_tokens(id TEXT PRIMARY KEY, digest TEXT, scopes TEXT, revoked INTEGER)").unwrap();
        db.execute(
            "INSERT INTO scan_tokens VALUES ('reader',?,'[\"review:read\"]',0)",
            [nas_market_trading::gateway::owner("fixture")],
        )
        .unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        for (path, header, value, code) in [
            (
                "/api/v1/review/rules?market=US",
                "authorization",
                "Bearer unknown",
                401,
            ),
            (
                "/api/v1/review/rules?market=US",
                "authorization",
                "Bearer fixture",
                200,
            ),
            (
                "/api/review/dashboard?market=CN&day=2024-02-29",
                "x-user",
                "operator",
                200,
            ),
            (
                "/api/v1/review/days/2024-02-29?market=US",
                "authorization",
                "Bearer fixture",
                404,
            ),
        ] {
            let req = Request::get(path)
                .header(header, value)
                .body(Full::new(Bytes::new()))
                .unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), code);
            let body: serde_json::Value =
                serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
            if path.contains("dashboard") {
                assert_eq!(body["week_start"], "2024-02-26")
            }
            if code == 200 && path.contains("rules") {
                assert_eq!(body["items"].as_array().unwrap().len(), 6)
            }
        }
    }

    #[tokio::test]
    async fn archive_sync_authorizes_coalesces_and_wakes_only_after_commit() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        db.execute_batch("CREATE TABLE scan_tokens(digest TEXT, scopes TEXT, revoked INTEGER)").unwrap();
        for (token, scope) in [("view", "review:read"), ("edit", "review:write")] {
            db.execute("INSERT INTO scan_tokens VALUES(?,?,0)", rusqlite::params![
                nas_market_trading::gateway::owner(token), serde_json::json!([scope]).to_string()
            ]).unwrap();
        }
        let wakes = UnixListener::bind(dir.path().join("scanner.sock")).unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        for (path, token, status) in [
            ("/api/v1/review/ledger/broker/sync", "view", 403),
            ("/api/review/ledger/opend/sync?start=2025-01-01", "", 422),
            ("/api/review/ledger/broker/sync?start=2025-01-01&end=2025-04-01", "", 422),
            ("/api/v1/review/ledger/broker/sync?start=2025-01-01&end=2025-03-31", "edit", 200),
            ("/api/review/ledger/opend/sync", "", 200),
            ("/api/review/ledger/broker/sync?start=2025-02-01&end=2025-02-01", "", 409),
        ] {
            let request = Request::post(path).header("x-user", "user")
                .header("authorization", format!("Bearer {token}")).body(Full::new(Bytes::new())).unwrap();
            let res = client.send_request(request).await.unwrap();
            assert_eq!(res.status(), status, "{path}");
            let data: serde_json::Value = serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
            if status == 200 {
                assert_eq!(data["state"], "queued");
                let (mut stream, _) = tokio::time::timeout(std::time::Duration::from_secs(2), wakes.accept()).await.unwrap().unwrap();
                let mut msg = vec![0; stream.read_u32().await.unwrap() as usize];
                stream.read_exact(&mut msg).await.unwrap();
                assert_eq!(msg, br#"["archive_wake",[]]"#);
                stream.write_all(b"\x00\xc8null").await.unwrap();
            } else if status != 409 {
                assert!(!nas_market_storage::archive_status::initialized(&db, "opend").unwrap());
            }
        }
        let span: String = db.query_row("SELECT range_start||'/'||range_end FROM ledger_broker_sync", [], |r|r.get(0)).unwrap();
        assert_eq!(span, "2025-01-01/2025-03-31");
    }

    #[tokio::test]
    async fn archive_status_migrates_legacy_rows_only_after_authorization_without_a_worker() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        db.execute_batch("CREATE TABLE scan_tokens(id TEXT PRIMARY KEY, digest TEXT, scopes TEXT, revoked INTEGER);
            CREATE TABLE ledger_opend_sync(singleton,state,message,last_success,range_start,range_end);
            CREATE TABLE ledger_opend_accounts(account,through,as_of);
            INSERT INTO ledger_opend_sync VALUES(1,'running','fixture','before',NULL,NULL);
            INSERT INTO ledger_opend_accounts VALUES('B',NULL,'y'),('A','old','x');").unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        for (path, header, value, code) in [
            ("/api/v1/review/ledger/opend", "authorization", "Bearer unseen", 401),
            ("/api/review/ledger/broker?market=CN", "x-user", "user", 422),
            ("/api/review/ledger/opend", "x-user", "user", 200),
            ("/api/review/ledger/broker", "x-user", "user", 200),
        ] {
            let req = Request::get(path).header(header, value).body(Full::new(Bytes::new())).unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), code, "{path}");
            let data: serde_json::Value = serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
            if code == 200 {
                assert_eq!(data["state"], "running");
                assert_eq!(data["last_success"], "before");
                assert_eq!(data["interval_seconds"], 300);
                assert_eq!(data["accounts"], serde_json::json!([{"account":"A","through":"old","as_of":"x"},
                    {"account":"B","through":null,"as_of":"y"}]));
            } else {
                assert!(!nas_market_storage::archive_status::initialized(&db,"opend").unwrap());
            }
        }
    }

    #[tokio::test]
    async fn two_review_clients_cannot_overwrite_the_same_revision_without_a_worker() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("market.db");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE scan_tokens(id TEXT PRIMARY KEY,digest TEXT,scopes TEXT,revoked INTEGER)",
        )
        .unwrap();
        db.execute(
            "INSERT INTO scan_tokens VALUES ('writer',?,'[\"review:write\"]',0)",
            [nas_market_trading::gateway::owner("fixture")],
        )
        .unwrap();
        let (mut browser, _stop, _) = fixture(dir.path()).await;
        let put = Request::put("/api/review/days/2026-10-15?market=US")
            .header("x-user", "desk")
            .header("origin", "http://desk")
            .header("host", "desk")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from_static(
                br#"{"traded":true,"lesson":"[[US.SPY]]"}"#,
            )))
            .unwrap();
        assert_eq!(browser.send_request(put).await.unwrap().status(), 200);
        for (revision, status) in [(0, 409), (1, 200), (1, 409)] {
            let patch = Request::patch("/api/v1/review/days/2026-10-15?market=US")
                .header("authorization", "Bearer fixture")
                .header("content-type", "application/json")
                .body(Full::new(Bytes::from(format!(
                    r#"{{"revision":{revision},"plan":"check"}}"#
                ))))
                .unwrap();
            let res = browser.send_request(patch).await.unwrap();
            assert_eq!(res.status(), status);
            if status == 200 {
                let data: serde_json::Value =
                    serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
                assert_eq!(data["mentioned_symbols"][0]["symbol"], "US.SPY");
                assert_eq!(data["revision"], 2);
            }
        }
    }

    #[tokio::test]
    async fn detailed_plan_retries_need_no_upstream_worker() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        let mut id = None;
        for _ in 0..2 {
            let req = Request::post("/api/review/ledger/plans?market=US")
                .header("x-user","fixture").header("host","desk").header("origin","http://desk")
                .header("content-type","application/json").body(Full::new(Bytes::from_static(
                    br#"{"symbol":"US.SPY","period":"5m","side":"BUY","trigger":"test","request_id":"demo","details":{"entry":{"items":[{"id":"entry","source":"EMA","period":"1d","signal":"above"}]}}}"#
                ))).unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), 200);
            let value: serde_json::Value =
                serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
            assert_eq!(
                value["details"]["entry"]["items"][0]["params"]["period"],
                20
            );
            assert_eq!(value["history"].as_array().unwrap().len(), 1);
            if let Some(previous) = id.replace(value["id"].clone()) {
                assert_eq!(previous, value["id"]);
            }
        }
        let rows: i64 = db
            .query_row("SELECT count(*) FROM ledger_requests", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[tokio::test]
    async fn ledger_imports_write_without_an_upstream_worker() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        for (route, payload) in [
            (
                "positions",
                r#"{"account":"fixture","as_of":"2026-10-16T12:00:00Z","complete":true,"rows":[{"kind":"stock","symbol":"US.SPY","code":"US.SPY","qty":4.5}]}"#,
            ),
            (
                "fills",
                r#"{"request_id":"fill","account":"fixture","kind":"option","symbol":"US.SPY","code":"US.SPY261016C500000","expiry":"2026-10-16","strike":500,"right":"C","at":"2026-10-15T12:00:00Z","qty":1,"price":3.5,"side":"SELL","manual_confirm":true}"#,
            ),
        ] {
            let req = Request::post(format!("/api/review/ledger/{route}?market=US"))
                .header("x-user", "fixture")
                .header("host", "desk")
                .header("origin", "http://desk")
                .header("content-type", "application/json")
                .body(Full::new(Bytes::from_static(payload.as_bytes())))
                .unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), 200);
            let _ = res.collect().await.unwrap();
        }
        for table in [
            "ledger_snapshot_receipts",
            "ledger_positions",
            "ledger_fills",
            "ledger_requests",
        ] {
            let rows: i64 = db
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(rows, 1);
        }
    }

    #[tokio::test]
    async fn review_validation_without_a_worker() {
        use serde_json::{json, Value};
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        db.execute_batch("CREATE TABLE scan_tokens(id TEXT PRIMARY KEY,digest TEXT,scopes TEXT,revoked INTEGER)").unwrap();
        db.execute(
            "INSERT INTO scan_tokens VALUES ('reader',?,'[\"review:read\"]',0)",
            [nas_market_trading::gateway::owner("reader")],
        ).unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        for (method, path, input, expected) in [
            ("GET", "dashboard", "", json!([["query","market"],["query","day"]])),
            ("GET", "ledger/book?market=XX&limit=0&offset=-1&kind=s", "",
                json!([["query","market"],["query","limit"],["query","offset"],["query","kind"]])),
            ("GET", "ledger/plans/x/daily?market=US&before=2023-02-29&limit=366", "",
                json!([["query","before"],["query","limit"]])),
            ("GET", "ledger/backlinks?market=CN&id=bad", "", json!([["query","kind"],["query","id"]])),
            ("POST", "ledger/reconcile", r#"{"opend_id":" "}"#,
                json!([["query","market"],["body","manual_id"],["body","broker_fill_id"]])),
            ("PUT", "ledger/plans/p/fills/f?market=CN", r#"{"revision":0}"#, json!([["body","revision"]])),
            ("PUT", "days/2026-01-01?market=CN",
                r#"{"revision":-1,"traded":"bad","violations":[1],"symbols":[{}]}"#,
                json!([["body","revision"],["body","traded"],["body","violations",0],["body","symbols",0,"symbol"]])),
            ("POST", "rules?market=US", r#"{"title":"","other":1}"#, json!([["body","title"],["body","other"]])),
            ("PUT", "weeks/2026-01-01?market=CN", "null", json!([["body"]])),
        ] {
            let req = Request::builder().method(method).uri(format!("/api/review/{path}"))
                .header("x-user","desk").header("origin","http://desk").header("host","desk")
                .header("content-type","application/json").body(Full::new(Bytes::from_static(input.as_bytes()))).unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), 422,"{path}");
            let data: Value = serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
            let issues = data["detail"].as_array().unwrap();
            assert_eq!(json!(issues.iter().map(|v| &v["loc"]).collect::<Vec<_>>()), expected,"{path}");
            if path.starts_with("ledger/book") {
                assert_eq!(issues[1],json!({"type":"greater_than_equal","loc":["query","limit"],
                    "msg":"Input should be greater than or equal to 1","input":"0","ctx":{"ge":1}}));
            }
        }
        let req = Request::put("/api/v1/review/days/2026-01-01")
            .header("authorization","Bearer reader").header("content-type","application/json")
            .body(Full::new(Bytes::from_static(b"{}"))).unwrap();
        assert_eq!(client.send_request(req).await.unwrap().status(),403);
        let tables:i64=db.query_row("SELECT count(*) FROM sqlite_master WHERE name LIKE 'review_%' OR name LIKE 'ledger_%'",[],|r|r.get(0)).unwrap();
        assert_eq!(tables,0);
        let req = Request::put("/api/review/days/2026-01-01?market=US")
            .header("x-user","desk").header("origin","http://desk").header("host","desk")
            .header("content-type","application/json")
            .body(Full::new(Bytes::from_static(br#"{"revision":"0.0","traded":"off","context":"journal"}"#))).unwrap();
        let res = client.send_request(req).await.unwrap();
        assert_eq!(res.status(),200);
        let data: Value=serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(data["traded"],false);
        assert_eq!(data["revision"],1);
    }

    #[tokio::test]
    async fn ledger_reads_initialize_their_tables_without_a_worker() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        for (path, code) in [
            ("/api/review/ledger/book?market=CN&symbol=BJ.430047", 200),
            ("/api/review/ledger/autofill/history?market=CN", 200),
            (
                "/api/review/ledger/autofill/history?market=US&symbol=invalid",
                422,
            ),
            ("/api/review/ledger/plans/missing/daily?market=CN", 404),
            ("/api/review/export?market=CN", 200),
        ] {
            let req = Request::get(path)
                .header("x-user", "fixture")
                .body(Full::new(Bytes::new()))
                .unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), code);
            let data: serde_json::Value =
                serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
            if path.contains("book") {
                assert_eq!(data["fills"], serde_json::json!([]))
            }
            if path.contains("export") {
                assert_eq!(data["version"], 2)
            }
        }
        let rules: i64 = db
            .query_row("SELECT count(*) FROM review_rules", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rules, 12);
    }

    #[tokio::test]
    async fn scoped_credential_lifecycle_with_no_upstream() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        db.execute_batch("CREATE TABLE scan_tokens(id TEXT PRIMARY KEY, digest TEXT UNIQUE, name TEXT, scopes TEXT, created REAL, revoked INTEGER DEFAULT 0)").unwrap();
        db.execute(
            "INSERT INTO scan_tokens VALUES('operator',?,'test','[\"tokens\"]',0,0)",
            [nas_market_trading::gateway::owner("operator")],
        )
        .unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        let issue = Request::post("/api/v1/tokens")
            .header("authorization", "Bearer operator")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from_static(br#"{"scopes":["tokens"]}"#)))
            .unwrap();
        let res = client.send_request(issue).await.unwrap();
        assert_eq!(res.status(), 200);
        let body: serde_json::Value =
            serde_json::from_slice(&res.collect().await.unwrap().to_bytes()).unwrap();
        let credential = format!("Bearer {}", body["token"].as_str().unwrap());
        let path = format!("/api/v1/tokens/{}", body["id"].as_str().unwrap());
        for (method, path, status) in [
            (Method::GET, "/api/v1/tokens", 200),
            (Method::DELETE, &path, 200),
            (Method::GET, "/api/v1/tokens", 401),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("authorization", &credential)
                .body(Full::new(Bytes::new()))
                .unwrap();
            let res = client.send_request(request).await.unwrap();
            assert_eq!(res.status(), status);
            let _ = res.collect().await.unwrap();
        }
    }

    #[tokio::test]
    async fn scan_browser_and_scoped_api_read_the_same_plans_without_a_worker() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("market.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE scan_tokens(digest TEXT,scopes TEXT,revoked INTEGER);
                          CREATE TABLE scan_plans(id TEXT,payload TEXT,updated REAL);
                          INSERT INTO scan_plans VALUES ('fixture','{}',1);",
        )
        .unwrap();
        db.execute_batch(r#"
            CREATE TABLE scan_jobs(id TEXT,payload TEXT);
            CREATE TABLE scan_job_history(id TEXT,payload TEXT);
            CREATE TABLE scan_job_pending_results(job_id TEXT,position INTEGER,payload TEXT);
            INSERT INTO scan_plans VALUES('snapshot','{"id":"snapshot","version":2,"periods":["1d"],"scope":{"kind":"symbols"},"rules":[]}',1);
            INSERT INTO scan_jobs VALUES('frozen','{"id":"frozen","status":"completed","done":1,"total":1,"finished":3,"created":1,"results":[],"plan":{"id":"snapshot","version":2},"monitor_snapshot":{"follow_watchlists":false},"market_feed":"fixture-feed","timing_version":9}');
        "#).unwrap();
        let token = nas_market_trading::gateway::owner("reader");
        db.execute(
            "INSERT INTO scan_tokens VALUES(?,? ,0)",
            [token.as_str(), r#"["read"]"#],
        )
        .unwrap();
        let (mut client, _stop, _) = fixture(dir.path()).await;
        for (method, path, user, bearer, status, challenge) in [
            (Method::GET, "/api/v1/markets", "", "Bearer reader", 200, false),
            (Method::GET, "/api/v1/markets", "user", "", 401, true),
            (
                Method::GET,
                "/api/scanner/plans/snapshot/results",
                "user",
                "",
                200,
                false,
            ),
            (
                Method::GET,
                "/api/v1/plans/snapshot/results",
                "",
                "Bearer reader",
                200,
                false,
            ),
            (Method::GET, "/api/scanner/plans", "", "", 401, false),
            (
                Method::GET,
                "/api/scanner/plans/fixture",
                "user",
                "",
                200,
                false,
            ),
            (Method::GET, "/api/v1/plans", "user", "", 401, true),
            (
                Method::GET,
                "/api/v1/plans",
                "",
                "Bearer reader",
                200,
                false,
            ),
            (
                Method::DELETE,
                "/api/v1/plans/fixture",
                "",
                "Bearer reader",
                403,
                false,
            ),
            (
                Method::DELETE,
                "/api/scanner/plans/fixture",
                "user",
                "",
                200,
                false,
            ),
            (
                Method::GET,
                "/api/v1/plans/fixture",
                "",
                "Bearer reader",
                404,
                false,
            ),
        ] {
            let req = Request::builder()
                .method(method)
                .uri(path)
                .header("x-user", user)
                .header("authorization", bearer)
                .body(Full::new(Bytes::new()))
                .unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), status);
            assert_eq!(res.headers().contains_key("www-authenticate"), challenge);
            res.collect().await.unwrap();
        }
    }

    #[tokio::test]
    async fn inbox_uses_one_private_worker_and_only_pre_dispatch_schema_fallback() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let root = tempfile::tempdir().unwrap();
        let (mut client, _stop, _) = fixture(root.path()).await;
        let worker = UnixListener::bind(root.path().join("scanner.sock")).unwrap();
        let schema = UnixListener::bind(root.path().join("chart.sock")).unwrap();
        let calls = async {
            for (expected, reply) in [
                (serde_json::json!(["inbox", [0, 0]]), Some((200, r#"{"read":0,"clear":0}"#))),
                (serde_json::json!(["inbox", [2, 2]]), Some((200, r#"{"read":2,"clear":2}"#))),
                (serde_json::json!(["inbox", [99, 0]]), Some((422, r#"{"detail":"通知位置已变化，请刷新"}"#))),
                // A lost reply may follow commitment; there must be no ASGI replay.
                (serde_json::json!(["inbox", [3, 3]]), None),
            ] {
                let (mut conn, _) = worker.accept().await.unwrap();
                let mut bytes = vec![0; conn.read_u32().await.unwrap() as usize];
                conn.read_exact(&mut bytes).await.unwrap();
                assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(), expected);
                if let Some((status, payload)) = reply {
                    conn.write_u16(status).await.unwrap();
                    conn.write_all(payload.as_bytes()).await.unwrap();
                }
            }
        };
        let compatibility = async {
            let (conn, _) = schema.accept().await.unwrap();
            let bound = service_fn(|req: Request<Incoming>| async move {
                assert_eq!(req.method(), Method::POST);
                assert_eq!(req.uri(), "/api/scanner/inbox?field=read&cursor=1.0");
                assert_eq!(req.into_body().collect().await.unwrap().to_bytes(), "{}");
                Ok::<_, Infallible>(response(StatusCode::OK, "application/json",
                    r#"{"read":2,"clear":2}"#))
            });
            hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(conn), bound).await.unwrap();
        };
        let browser = async {
            for (method, query, trusted, site, status, expected) in [
                (Method::GET, "", false, "", 401, None),
                (Method::POST, "?field=clear&cursor=2", true, "cross-site", 403, None),
                (Method::GET, "", true, "", 200, Some(r#"{"read":0,"clear":0}"#)),
                (Method::POST, "?field=clear&cursor=2", true, "", 200, Some(r#"{"read":2,"clear":2}"#)),
                (Method::POST, "?field=read&cursor=99", true, "", 422, Some(r#"{"detail":"通知位置已变化，请刷新"}"#)),
                (Method::POST, "?field=read&cursor=1.0", true, "", 200, Some(r#"{"read":2,"clear":2}"#)),
                (Method::POST, "?field=clear&cursor=3", true, "", 500, None),
            ] {
                let mut req = Request::builder().method(method).uri(format!("/api/scanner/inbox{query}"));
                if trusted { req = req.header("x-user", "fixture"); }
                if !site.is_empty() { req = req.header("sec-fetch-site", site); }
                let res = client.send_request(req.body(Full::new(Bytes::from_static(b"{}"))).unwrap()).await.unwrap();
                assert_eq!(res.status(), status);
                let data = res.collect().await.unwrap().to_bytes();
                if let Some(expected) = expected { assert_eq!(&data[..], expected.as_bytes()); }
            }
        };
        // Retain the compatibility listener during all requests; a replay after
        // lost worker reply would hang the browser (or return the wrong status).
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(calls, compatibility, browser);
        }).await.unwrap();
    }

    #[tokio::test]
    async fn proxy_preserves_payload_query_and_headers_and_replaces_peer() {
        let root = tempfile::tempdir().unwrap();
        let worker = UnixListener::bind(root.path().join("chart.sock")).unwrap();
        let (mut client, _stop, physical) = fixture(root.path()).await;
        let capture = tokio::spawn(async move {
            let (upstream, _) = worker.accept().await.unwrap();
            let echo = service_fn(move |req: Request<Incoming>| {
                assert_eq!(req.uri(), "/api/echo?x=a%2Bb&x=z");
                assert_eq!(req.method(), Method::POST);
                assert_eq!(req.headers().get_all("x-private-fixture").iter().count(), 1);
                assert_eq!(req.headers()["x-private-fixture"], physical);
                assert_eq!(req.headers()[COOKIE], "a=1; b=2");
                assert_eq!(req.headers()["host"], "chart.example:8000");
                let res = Response::builder()
                    .status(201)
                    .header(SET_COOKIE, "a=1")
                    .header(SET_COOKIE, "b=2")
                    .body(req.into_body())
                    .unwrap();
                async move { Ok::<_, Infallible>(res) }
            });
            hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(upstream), echo)
                .await
                .unwrap();
        });
        let bytes = Bytes::from((0..775_000).map(|i| i as u8).collect::<Vec<_>>());
        let req = Request::post("/api/echo?x=a%2Bb&x=z")
            .header("host", "chart.example:8000")
            .header(COOKIE, "a=1; b=2")
            .header("x-private-fixture", "spoof")
            .header("x-private-fixture", "second")
            .body(Full::new(bytes.clone()))
            .unwrap();
        let res = client.send_request(req).await.unwrap();
        assert_eq!(res.status(), 201);
        assert_eq!(
            res.headers()
                .get_all(SET_COOKIE)
                .iter()
                .map(|v| v.to_str().unwrap())
                .collect::<Vec<_>>(),
            ["a=1", "b=2"]
        );
        assert_eq!(res.collect().await.unwrap().to_bytes(), bytes);
        capture.await.unwrap();
    }
}
