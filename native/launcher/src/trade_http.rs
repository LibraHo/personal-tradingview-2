//! TLS-only public trade listener. Authenticated account state stays with the
//! single trading worker while its routes migrate.
use crate::chart_http::{full, proxy, response, Body};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::header::{HeaderName, HeaderValue, LOCATION, UPGRADE};
use hyper::{Method, Request, Response, StatusCode};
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
}

impl Trade {
    pub fn load(socket: PathBuf) -> io::Result<Self> {
        #[derive(serde::Deserialize)]
        struct Config {
            peer_header: String,
        }
        let config: Config = serde_json::from_slice(&fs::read(socket.with_extension("json"))?)?;
        let peer =
            HeaderName::from_bytes(config.peer_header.as_bytes()).map_err(io::Error::other)?;
        Ok(Self { socket, peer })
    }

    pub async fn serve(
        &self,
        req: Request<Incoming>,
        peer: SocketAddr,
        local: SocketAddr,
    ) -> Response<Body> {
        let path = req.uri().path();
        if req.method() == Method::GET
            && matches!(path, "/health" | "/")
            && !req.headers().contains_key(UPGRADE)
        {
            // Preserve the middleware's admission and headers on oversized or unusual requests.
            let normal = req.headers().get("content-length").map_or(true, |v| {
                v.to_str()
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok())
                    .is_some_and(|length| length <= 32768)
            });
            if normal {
                let mut res = if path == "/health" {
                    response(StatusCode::OK, "application/json", r#"{"ok":true}"#)
                } else {
                    let mut page = Response::new(full(""));
                    *page.status_mut() = StatusCode::TEMPORARY_REDIRECT;
                    page.headers_mut()
                        .insert(LOCATION, HeaderValue::from_static("/trade"));
                    page
                };
                secure_headers(&mut res);
                return res;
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
