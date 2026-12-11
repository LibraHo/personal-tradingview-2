//! Public chart listener. The remaining ASGI routes share a private Unix socket.
use bytes::Bytes;
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full};
use hyper::body::Incoming;
use hyper::header::{HeaderName, HeaderValue, CACHE_CONTROL, CONTENT_TYPE, UPGRADE};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use nas_market_trading::market_gateway::{self, Access};
use rusqlite::types::Value;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering, Arc};
use std::{env, fs, io};
use tokio::net::{TcpListener, TcpStream, UnixStream};
use tokio::sync::watch;
use tokio::task::JoinSet;

type Body = UnsyncBoxBody<Bytes, hyper::Error>;

fn response(status: StatusCode, kind: &'static str, data: impl Into<Bytes>) -> Response<Body> {
    let mut res = Response::new(
        Full::new(data.into())
            .map_err(|never| match never {})
            .boxed_unsync(),
    );
    *res.status_mut() = status;
    res.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    res
}

#[derive(serde::Deserialize)]
struct Config {
    index: PathBuf,
    database: PathBuf,
    lan_origin: String,
    public_origin: String,
    peer_header: String,
}

struct Chart {
    socket: PathBuf,
    config: Config,
    metadata: HeaderName,
    trusted_header: String,
}

impl Chart {
    fn load(socket: PathBuf) -> io::Result<Self> {
        let config: Config = serde_json::from_slice(&fs::read(socket.with_extension("json"))?)?;
        let metadata = HeaderName::from_bytes(config.peer_header.as_bytes())
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        Ok(Self {
            socket,
            config,
            metadata,
            trusted_header: env::var("TRUSTED_USER_HEADER").unwrap_or_default(),
        })
    }

    fn get(&self, theme: bool) -> Option<Response<Body>> {
        let (mut res, cache) = if theme {
            if !self.config.database.is_file() {
                return None;
            }
            let value = match nas_market_settings::read(&self.config.database, "theme").ok()? {
                None => serde_json::Value::Null,
                Some(Value::Text(s)) => serde_json::from_str(&s).ok()?,
                _ => return None,
            };
            // Historical/custom values use the original serializer (including number precision).
            if !value.is_null() && !matches!(value.as_str(), Some("light" | "dark")) {
                return None;
            }
            (
                response(
                    StatusCode::OK,
                    "application/json",
                    serde_json::json!({"value":value}).to_string(),
                ),
                "no-store",
            )
        } else {
            let html = fs::read_to_string(&self.config.index)
                .ok()?
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            (
                response(
                    StatusCode::OK,
                    "text/html; charset=utf-8",
                    market_gateway::public_html(
                        &html,
                        &self.config.lan_origin,
                        &self.config.public_origin,
                    ),
                ),
                "no-store, max-age=0",
            )
        };
        res.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static(cache));
        Some(res)
    }

    async fn serve(
        self: Arc<Self>,
        req: Request<Incoming>,
        peer: SocketAddr,
        local: SocketAddr,
    ) -> Result<Response<Body>, Infallible> {
        let path = req.uri().path();
        let theme = path == "/api/settings/theme" && req.uri().query().is_none();
        if req.method() == Method::GET
            && (theme || matches!(path, "/" | "/chart" | "/trade"))
            && !req.headers().contains_key(UPGRADE)
        {
            let trusted = self.trusted_header.is_empty()
                || req
                    .headers()
                    .get(&self.trusted_header)
                    .is_some_and(|v| !v.as_bytes().is_empty());
            if let Access::Denied(code, detail) =
                market_gateway::authorize("GET", path, "", "", "", trusted)
            {
                return Ok(response(
                    StatusCode::from_u16(code).unwrap(),
                    "application/json",
                    serde_json::json!({"detail":detail}).to_string(),
                ));
            }
            let chart = self.clone();
            if let Ok(Some(res)) = tokio::task::spawn_blocking(move || chart.get(theme)).await {
                return Ok(res);
            }
        }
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

async fn proxy(
    socket: &Path,
    header: &HeaderName,
    mut req: Request<Incoming>,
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

async fn connection(
    client: TcpStream,
    state: Arc<Chart>,
    peer: SocketAddr,
    local: SocketAddr,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut builder = hyper::server::conn::http1::Builder::new();
    // Match the public Granian HTTP/1 header timeout and request buffer.
    builder
        .timer(TokioTimer::new())
        .max_buf_size(8192 + 4096 * 100);
    let service = service_fn(move |req| state.clone().serve(req, peer, local));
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

async fn listen() -> io::Result<u8> {
    let socket = env::var_os("NAS_MARKET_UPSTREAM_SOCKET")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing chart socket"))?;
    while !socket.exists() {
        if super::STOP.load(Ordering::Relaxed) {
            return Ok(0);
        }
        tokio::time::sleep(super::POLL).await;
    }
    let chart = Arc::new(Chart::load(socket)?);
    let listener = TcpListener::bind(("0.0.0.0", 8000)).await?;
    let (stop, _) = watch::channel(false);
    let mut connections = JoinSet::new();
    let mut timer = tokio::time::interval(super::POLL);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (client,peer) = accepted?;
                let local = client.local_addr()?;
                connections.spawn(connection(client, chart.clone(), peer, local, stop.subscribe()));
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

pub fn run() -> io::Result<u8> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(listen())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::client::conn::http1::SendRequest;
    use hyper::header::{COOKIE, SET_COOKIE};
    use tokio::net::UnixListener;

    async fn fixture(root: &Path) -> (SendRequest<Full<Bytes>>, watch::Sender<bool>, String) {
        let config = Config {
            index: root.join("index.html"),
            database: root.join("market.db"),
            lan_origin: "https://example.test".into(),
            public_origin: String::new(),
            peer_header: "x-private-fixture".into(),
        };
        let state = Chart {
            socket: root.join("chart.sock"),
            metadata: HeaderName::from_static("x-private-fixture"),
            trusted_header: "x-user".into(),
            config,
        };
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let local = listener.local_addr().unwrap();
        let client = TcpStream::connect(local).await.unwrap();
        let (server, peer) = listener.accept().await.unwrap();
        let (stop, shutdown) = watch::channel(false);
        tokio::spawn(connection(server, Arc::new(state), peer, local, shutdown));
        let (sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(client))
            .await
            .unwrap();
        tokio::spawn(conn);
        let physical = format!("127.0.0.1 {} 127.0.0.1 {}", peer.port(), local.port());
        (sender, stop, physical)
    }

    #[tokio::test]
    async fn native_reads_work_with_no_upstream_and_preserve_authorization() {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join("index.html"),
            "<html lang='zh'>\r\n</html>",
        )
        .unwrap();
        let database = root.path().join("market.db");
        let db = rusqlite::Connection::open(&database).unwrap();
        db.execute(
            "CREATE TABLE settings (key TEXT PRIMARY KEY,value TEXT)",
            [],
        )
        .unwrap();
        let (mut client, _stop, _) = fixture(root.path()).await;
        for (path, user, status, cache, content) in [
            ("/chart?q=1", "", 401, "", r#"{"detail":"登录后访问"}"#),
            ("/trade", "operator", 200, "no-store, max-age=0", "<html data-market-entry=\"public\" data-lan-origin=\"https://example.test\" data-public-origin=\"\" lang='zh'>\n</html>"),
            ("/api/settings/theme", "operator", 200, "no-store", r#"{"value":null}"#),
            ("/api/settings/theme?since=abc", "operator", 502, "", r#"{"detail":"行情服务暂不可用"}"#),
        ] {
            let req = Request::get(path).header("x-user",user).body(Full::new(Bytes::new())).unwrap();
            let res = client.send_request(req).await.unwrap();
            assert_eq!(res.status(), status);
            assert_eq!(res.headers().get(CACHE_CONTROL).map_or("", |v| v.to_str().unwrap()),cache);
            assert_eq!(res.collect().await.unwrap().to_bytes(),content);
        }
        for (value, expected) in [
            (r#""dark""#, 200),
            (r#""light""#, 200),
            (r#"{"old":1}"#, 502),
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
