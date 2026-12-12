//! HTTPS chart/agent routes for the combined deployment's loopback market listener.
use crate::chart_http::{response, Body};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{header::*, HeaderMap, Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use nas_market_trading::chart_proxy::{self, Forward};
use std::{io, net::SocketAddr, time::Duration};
use tokio::net::TcpStream;

pub struct Route {
    policy: Forward,
    path: String,
}

impl Route {
    // Constructed only for the independently authenticated drawing gateway.
    pub fn drawing(method: &Method, raw: &str) -> Option<Self> {
        let path = raw.strip_prefix("/api/drawings/")?;
        let policy = chart_proxy::route("drawing", method.as_str(), path)?;
        Some(Self {
            policy,
            path: raw.to_owned(),
        })
    }

    pub fn parse(method: &Method, raw: &str) -> Option<Self> {
        if raw.contains('%') || raw.split('/').any(|s| matches!(s, "." | "..")) {
            return None;
        }
        let (group, path) = if let Some(path) = raw.strip_prefix("/api/market/") {
            ("market", path)
        } else {
            let path = raw.strip_prefix("/api/v1/")?;
            // These handlers are also registered at their canonical path on the local listener.
            // Retain the schema router for arbitrary agent paths, including its slash redirects.
            if !agent_route(method, raw, path) {
                return None;
            }
            ("agent", path)
        };
        if !matches!(
            *method,
            Method::GET | Method::PUT | Method::POST | Method::DELETE
        ) && !(group == "agent" && method == Method::PATCH)
        {
            return None;
        }
        let policy = chart_proxy::route(group, method.as_str(), path)?;
        let path = format!("{}{path}", policy.prefix);
        Some(Self { policy, path })
    }

    pub async fn send(
        self,
        target: SocketAddr,
        agent: &HeaderValue,
        req: Request<Body>,
    ) -> Response<Body> {
        let limit = self.policy.max_bytes as u64;
        if req.body().size_hint().exact().is_some_and(|n| n > limit) {
            return super::trade_http::secure_error(413, "请求过大");
        }
        let (parts, body) = req.into_parts();
        let Ok(body) = body.collect().await else {
            return super::trade_http::internal_error();
        };
        let timeout = Duration::from_secs(self.policy.timeout.into());
        let mut path = self.path;
        if let Some(query) = parts.uri.query().filter(|q| !q.is_empty()) {
            path.push('?');
            path.push_str(query);
        }
        let reply = exchange(
            target,
            Some(&self.policy),
            agent,
            parts.method,
            &path,
            parts.headers,
            body.to_bytes(),
            timeout,
        )
        .await;
        let mut res = match reply {
            Ok((status, data)) => {
                let mut res = response(status, "application/json", data);
                if self.policy.challenge && status == StatusCode::UNAUTHORIZED {
                    res.headers_mut()
                        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
                }
                res
            }
            Err(_) => return super::trade_http::secure_error(503, self.policy.offline),
        };
        super::trade_http::secure_headers(&mut res);
        res
    }
}

// The TLS wildcard and the public API share canonical paths. Leave redirect
// handling to the compatibility router when the path is outside this inventory.
fn agent_route(method: &Method, raw: &str, path: &str) -> bool {
    if method == Method::PATCH {
        return path
            .strip_prefix("review/days/")
            .is_some_and(chart_proxy::review_day);
    }
    if crate::scanner::Route::parse(method, raw).is_some() {
        return true;
    }
    let parts: Vec<_> = path.split('/').collect();
    if parts.contains(&"") {
        return false;
    }
    matches!(
        (method, parts.as_slice()),
        (
            &Method::GET,
            ["sectors" | "emotion" | "limit-up" | "bars" | "quotes" | "health" | "monitors"]
        ) | (
            &Method::GET,
            ["sectors", "heatmap" | "members"] | ["emotion", "analytics"] | ["monitors", _]
        ) | (&Method::POST, ["stock-watches" | "monitors"])
            | (&Method::PUT | &Method::DELETE, ["monitors", _])
            | (
                &Method::POST,
                ["monitors", _, _]
                    | ["plans", _, "run"]
                    | ["jobs", _, "retry" | "cancel" | "pause" | "resume"]
            )
            | (
                &Method::POST,
                ["review", "ledger", "autofill"] | ["review", "ledger", "broker" | "opend", "sync"]
            )
    )
}

use hyper::body::Body as HttpBody;

async fn exchange(
    target: SocketAddr,
    policy: Option<&Forward>,
    agent: &HeaderValue,
    method: Method,
    path: &str,
    headers: HeaderMap,
    body: Bytes,
    timeout: Duration,
) -> io::Result<(StatusCode, Bytes)> {
    // Build a fresh upstream request. Cookies, CSRF, Origin, Host and peer metadata
    // from the browser must never become credentials for the public market port.
    let mut outgoing = Request::builder()
        .method(method.clone())
        .uri(path)
        .header(HOST, target.to_string())
        .header(ACCEPT_ENCODING, "identity")
        .header(CONNECTION, "close")
        .header(USER_AGENT, agent.clone());
    if let Some(policy) = policy {
        outgoing = outgoing.header(CONTENT_TYPE, "application/json");
        if policy.authorization {
            outgoing = outgoing.header(
                AUTHORIZATION,
                headers
                    .get(AUTHORIZATION)
                    .cloned()
                    .unwrap_or_else(|| HeaderValue::from_static("")),
            );
        }
        if let Some(value) = headers
            .get(policy.optional_header)
            .filter(|v| !v.is_empty())
        {
            outgoing = outgoing.header(policy.optional_header, value);
        }
    }
    let body = if method == Method::GET {
        Bytes::new()
    } else {
        body
    };
    let outgoing = outgoing.body(Full::new(body)).map_err(io::Error::other)?;
    let stream = tokio::time::timeout(timeout, TcpStream::connect(target)).await??;
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(io::Error::other)?;
    tokio::spawn(conn);
    let upstream = tokio::time::timeout(timeout, sender.send_request(outgoing))
        .await?
        .map_err(io::Error::other)?;
    let status = upstream.status();
    let mut body = upstream.into_body();
    let mut bytes = bytes::BytesMut::new();
    while let Some(frame) = tokio::time::timeout(timeout, body.frame()).await? {
        if let Ok(data) = frame.map_err(io::Error::other)?.into_data() {
            bytes.extend_from_slice(&data);
        }
    }
    Ok((status, bytes.freeze()))
}

pub async fn schema(agent: &HeaderValue) -> Result<Bytes, &'static str> {
    let target = SocketAddr::from(([127, 0, 0, 1], 8000));
    let (status, data) = exchange(
        target,
        None,
        agent,
        Method::GET,
        "/openapi.json",
        HeaderMap::new(),
        Bytes::new(),
        Duration::from_secs(10),
    )
    .await
    .map_err(|err| {
        if err.kind() == io::ErrorKind::TimedOut {
            "TimeoutError"
        } else {
            "URLError"
        }
    })?;
    if status.is_success() {
        Ok(data)
    } else {
        Err("HTTPError")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart_http::full;
    use hyper::service::service_fn;
    use std::convert::Infallible;
    use tokio::net::TcpListener;

    #[test]
    fn canonical_agent_gateway_matches_the_frozen_service_inventory() {
        let inventory = include_str!("../../../docs/ROUTES.md");
        let mut total = 0;
        for row in inventory.lines().filter(|row| row.starts_with("| 看盘 |")) {
            let fields: Vec<_> = row.split('|').map(str::trim).collect();
            let path = fields[3].trim_matches('`');
            if !path.starts_with("/api/v1/") {
                continue;
            }
            let sample = path
                .split('/')
                .map(|s| match s {
                    "{day}" => "2026-10-12",
                    "{action}" => "start",
                    x if x.starts_with('{') => "0123456789abcdef0123456789abcdef",
                    x => x,
                })
                .collect::<Vec<_>>()
                .join("/");
            let method = Method::from_bytes(fields[2].as_bytes()).unwrap();
            assert!(
                Route::parse(&method, &sample).is_some(),
                "{method} {sample}"
            );
            total += 1;
        }
        assert!(total > 60);
        assert!(Route::parse(&Method::PATCH, "/api/v1/review/days/invalid").is_none());
        assert!(Route::parse(&Method::PATCH, "/api/market/scanner/plans").is_none());
    }

    #[tokio::test]
    async fn browser_and_scoped_routes_send_only_their_contract_headers() {
        for (path, expected, authorization) in [
            (
                "/api/market/scanner/scope-preview",
                "/api/scanner/scope-preview",
                false,
            ),
            ("/api/v1/scope-preview", "/api/v1/scope-preview", true),
            ("/api/drawings/objects", "/api/drawings/objects", true),
        ] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let target = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (s, _) = listener.accept().await.unwrap();
                hyper::server::conn::http1::Builder::new()
                    .serve_connection(
                        TokioIo::new(s),
                        service_fn(move |req: Request<hyper::body::Incoming>| async move {
                            assert_eq!(req.method(), Method::POST);
                            assert_eq!(req.uri().path(), expected);
                            assert_eq!(req.uri().query(), Some("symbol=US.BRK%2EB&v=1&v=2"));
                            assert_eq!(
                                req.headers()
                                    .get(AUTHORIZATION)
                                    .map(|v| v.to_str().unwrap()),
                                authorization.then_some("Bearer fixture")
                            );
                            for key in [
                                "cookie",
                                "x-csrf-token",
                                "origin",
                                "x-nas-market-peer",
                                "x-forwarded-for",
                            ] {
                                assert!(!req.headers().contains_key(key));
                            }
                            assert_eq!(req.headers()[CONTENT_TYPE], "application/json");
                            assert_eq!(req.headers()[USER_AGENT], "test-agent");
                            if expected.starts_with("/api/drawings/") {
                                assert_eq!(req.headers()[IF_MATCH], r#""3""#);
                                assert!(!req.headers().contains_key("idempotency-key"));
                            } else {
                                assert_eq!(req.headers()["idempotency-key"], "offline-1");
                                assert!(!req.headers().contains_key(IF_MATCH));
                            }
                            assert_eq!(req.into_body().collect().await.unwrap().to_bytes(), "{}");
                            Ok::<_, Infallible>(
                                Response::builder()
                                    .status(409)
                                    .header(SET_COOKIE, "upstream=fixture")
                                    .body(full("raw upstream bytes"))
                                    .unwrap(),
                            )
                        }),
                    )
                    .await
                    .unwrap();
            });
            let req = Request::post(format!("{path}?symbol=US.BRK%2EB&v=1&v=2"))
                .header(AUTHORIZATION, "Bearer fixture")
                .header("idempotency-key", "offline-1")
                .header(IF_MATCH, r#""3""#)
                .header(COOKIE, "fixture=secret")
                .header("x-csrf-token", "fixture-csrf")
                .header("origin", "https://example.test")
                .header("x-nas-market-peer", "fixture")
                .header("x-forwarded-for", "fixture")
                .body(full("{}"))
                .unwrap();
            let route = if path.starts_with("/api/drawings/") {
                Route::drawing(req.method(), req.uri().path())
            } else {
                Route::parse(req.method(), req.uri().path())
            }
            .unwrap();
            let result = route
                .send(target, &HeaderValue::from_static("test-agent"), req)
                .await;
            assert_eq!(result.status(), 409);
            assert!(!result.headers().contains_key(SET_COOKIE));
            assert_eq!(result.headers()[CACHE_CONTROL], "no-store");
            assert_eq!(
                result.collect().await.unwrap().to_bytes(),
                "raw upstream bytes"
            );
            server.await.unwrap();
        }
        assert!(Route::parse(&Method::POST, "/api/market/trade/commit").is_none());
        assert!(Route::parse(&Method::POST, "/api/v1/plans/../trade").is_none());
    }
}
