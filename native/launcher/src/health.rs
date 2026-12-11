//! Compose probes use only the fixed, in-container loopback listeners.
use bytes::Bytes;
use http_body_util::Empty;
use hyper::{client::conn::http1, Request, StatusCode};
use hyper_util::rt::TokioIo;
use std::{io, net::Ipv4Addr, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{
    rustls::{
        self,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::{self, CryptoProvider},
        pki_types::{CertificateDer, ServerName, UnixTime},
        DigitallySignedStruct, SignatureScheme,
    },
    TlsConnector,
};

// A NAS certificate is commonly issued for its LAN name, while the health
// request always goes to 127.0.0.1. Accept that single check destination and
// still require the peer to prove possession of the handshake signing key.
#[derive(Debug)]
struct LoopbackProbe(Arc<CryptoProvider>);
impl ServerCertVerifier for LoopbackProbe {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if name == &ServerName::from(Ipv4Addr::LOCALHOST) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "health probes require loopback".into(),
            ))
        }
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls12_signature(
            message,
            cert,
            sig,
            &self.0.signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls13_signature(
            message,
            cert,
            sig,
            &self.0.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

async fn status(
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    path: &str,
    port: u16,
) -> io::Result<()> {
    let (mut client, driver) = http1::handshake(TokioIo::new(stream))
        .await
        .map_err(io::Error::other)?;
    tokio::spawn(driver);
    let req = Request::get(path)
        .header("Host", format!("127.0.0.1:{port}"))
        .header("Connection", "close")
        .body(Empty::<Bytes>::new())
        .map_err(io::Error::other)?;
    let res = client.send_request(req).await.map_err(io::Error::other)?;
    if res.status() == StatusCode::OK {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "loopback {path} returned {}",
            res.status()
        )))
    }
}

async fn probe(secure: bool) -> io::Result<()> {
    let port = if secure { 8443 } else { 8000 };
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
    if !secure {
        return status(stream, "/api/status", port).await;
    }
    let provider = Arc::new(crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(LoopbackProbe(provider)))
        .with_no_client_auth();
    let stream = TlsConnector::from(Arc::new(tls))
        .connect(ServerName::from(Ipv4Addr::LOCALHOST), stream)
        .await?;
    status(stream, "/health", port).await
}

pub fn run(combined: bool) -> io::Result<u8> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            timeout(Duration::from_secs(3), probe(false)).await??;
            if combined {
                timeout(Duration::from_secs(3), probe(true)).await??;
            }
            Ok(0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn plain_probe_checks_path_and_status_without_following_redirects() {
        for code in [200, 204, 301, 401, 500] {
            let (client, mut server) = tokio::io::duplex(1024);
            let task = tokio::spawn(async move {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(server.read_u8().await.unwrap());
                }
                let request = String::from_utf8(request).unwrap();
                assert!(request.starts_with("GET /api/status HTTP/1.1\r\n"));
                assert!(request.to_lowercase().contains("host: 127.0.0.1:8000\r\n"));
                server.write_all(format!("HTTP/1.1 {code} Fixture\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n").as_bytes()).await.unwrap();
            });
            assert_eq!(
                status(client, "/api/status", 8000).await.is_ok(),
                code == 200
            );
            task.await.unwrap();
        }
    }
}
