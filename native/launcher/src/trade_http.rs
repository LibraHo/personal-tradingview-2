//! TLS-only public trade listener. Authenticated account state stays with the
//! single trading worker while its routes migrate.
use crate::chart_http::{full, proxy, response, Body};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::header::{HeaderName, HeaderValue, LOCATION, UPGRADE};
use hyper::{header::HeaderMap, Method, Request, Response, StatusCode};
use nas_market_trading::{
    gateway::{self, Access},
    session_store::SessionStore,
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

fn secure_headers(res: &mut Response<Body>) {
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

pub struct Trade {
    socket: PathBuf,
    peer: HeaderName,
    public_origin: String,
    credential_root: PathBuf,
    sessions: SessionStore,
}

impl Trade {
    pub fn load(socket: PathBuf) -> io::Result<Self> {
        #[derive(serde::Deserialize)]
        struct Config {
            peer_header: String,
            public_origin: String,
            credential_root: PathBuf,
        }
        let config: Config = serde_json::from_slice(&fs::read(socket.with_extension("json"))?)?;
        let peer =
            HeaderName::from_bytes(config.peer_header.as_bytes()).map_err(io::Error::other)?;
        let sessions = SessionStore::attach(socket.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        Ok(Self {
            socket,
            peer,
            sessions,
            public_origin: config.public_origin,
            credential_root: config.credential_root,
        })
    }

    fn admit(
        &self,
        method: &Method,
        path: &str,
        headers: &HeaderMap,
    ) -> io::Result<Option<Response<Body>>> {
        let header = |name: &str| headers.get(name).map_or(Some(""), |h| h.to_str().ok());
        let (Some(origin), Some(host), Some(site), Some(cookie), Some(csrf), Some(size)) = (
            header("origin"),
            header("host"),
            header("sec-fetch-site"),
            header("cookie"),
            header("x-csrf-token"),
            header("content-length"),
        ) else {
            return Ok(None);
        };
        let size = if size.is_empty() {
            0
        } else if let Ok(n) = size.parse::<u64>() {
            n.min(524289) as u32
        } else {
            return Ok(None);
        };
        let cookie = cookie
            .split(';')
            .filter_map(|s| s.split_once('='))
            .filter(|(k, _)| k.trim() == "__Host-nmt-session")
            .map(|(_, v)| v.trim())
            .last()
            .unwrap_or("");
        if cookie.starts_with('"') {
            return Ok(None);
        } // Retain Starlette's quoted-cookie decoder.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64();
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
            return Ok(Some(response(
                StatusCode::from_u16(status).unwrap(),
                "application/json",
                serde_json::json!({"detail":detail}).to_string(),
            )));
        }
        if method != Method::GET {
            return Ok(None);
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
            _ => return Ok(None),
        };
        secure_headers(&mut res);
        Ok(Some(res))
    }

    pub async fn serve(
        self: &Arc<Self>,
        req: Request<Incoming>,
        peer: SocketAddr,
        local: SocketAddr,
    ) -> Response<Body> {
        if !req.headers().contains_key(UPGRADE) && !req.uri().path().contains('%') {
            let trade = Arc::clone(self);
            let method = req.method().clone();
            let path = req.uri().path().to_owned();
            let headers = req.headers().clone();
            match tokio::task::spawn_blocking(move || trade.admit(&method, &path, &headers)).await {
                Ok(Ok(Some(res))) => return res,
                Ok(Ok(None)) => {}
                _ => {
                    return response(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "text/plain; charset=utf-8",
                        "Internal Server Error",
                    )
                }
            }
        }
        proxy(
            &self.socket,
            &self.peer,
            req.map(BodyExt::boxed_unsync),
            peer,
            local,
        )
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
    async fn account_admission_and_auth_status_share_the_worker_session() {
        let root = tempfile::tempdir().unwrap();
        let mut state = SessionStore::create(root.path()).unwrap();
        let socket = root.path().join("trade.sock");
        let config = serde_json::json!({"peer_header":"x-test-peer","public_origin":"https://example.test","credential_root":root.path()});
        fs::write(
            socket.with_extension("json"),
            serde_json::to_vec(&config).unwrap(),
        )
        .unwrap();
        let trade = Trade::load(socket).unwrap();
        let mut headers = HeaderMap::new();
        let auth = trade
            .admit(&Method::GET, "/api/trade/auth", &headers)
            .unwrap()
            .unwrap();
        assert_eq!(
            auth.collect().await.unwrap().to_bytes(),
            r#"{"setup_required":true,"authenticated":false,"csrf":null}"#
        );
        assert_eq!(
            trade
                .admit(&Method::GET, "/api/trade/accounts", &headers)
                .unwrap()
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
        let auth = trade
            .admit(&Method::GET, "/api/trade/auth", &headers)
            .unwrap()
            .unwrap();
        assert_eq!(
            auth.collect().await.unwrap().to_bytes(),
            r#"{"setup_required":true,"authenticated":true,"csrf":"test-csrf"}"#
        );
        assert_eq!(
            trade
                .admit(&Method::POST, "/api/trade/preview", &headers)
                .unwrap()
                .unwrap()
                .status(),
            403
        );
        headers.insert("x-csrf-token", HeaderValue::from_static("test-csrf"));
        assert!(trade
            .admit(&Method::POST, "/api/trade/preview", &headers)
            .unwrap()
            .is_none());
        state
            .update(|s| s.revoke(&gateway::owner("fixture")))
            .unwrap();
        assert_eq!(
            trade
                .admit(&Method::GET, "/api/trade/accounts", &headers)
                .unwrap()
                .unwrap()
                .status(),
            401
        );
    }
}
