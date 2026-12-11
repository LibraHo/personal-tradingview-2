//! Read-only WSS bridge between an authorized operator and the local market feed.
use crate::chart_http::{full, Body};
use crate::trade_http::{session_cookie, Trade};
use futures_util::{SinkExt, StreamExt};
use hyper::{body::Incoming, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use nas_market_trading::gateway;
use std::{sync::Arc, time::Duration};
use tokio::time::{interval_at, timeout, Instant};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        handshake::server::create_response_with_body,
        protocol::{frame::coding::CloseCode, CloseFrame, Role, WebSocketConfig},
        Message,
    },
    WebSocketStream,
};

pub async fn upgrade(
    trade: &Arc<Trade>,
    req: &mut Request<Incoming>,
    public: &str,
) -> Option<Response<Body>> {
    if req.uri().path() != "/api/market/stream" {
        return None;
    }
    let handshake = create_response_with_body(req, || full("")).ok()?;
    let header = |key| req.headers().get(key).map_or(Some(""), |v| v.to_str().ok());
    let origin = header("origin")?;
    let expected = format!("https://{}", header("host")?);
    let owner = gateway::owner(session_cookie(header("cookie")?)?);
    if origin.is_empty()
        || (origin != expected && origin != public)
        || !trade.operator_valid(&owner).await
    {
        let mut denied = Response::new(full(""));
        *denied.status_mut() = StatusCode::FORBIDDEN;
        return Some(denied);
    }
    let url = format!(
        "ws://127.0.0.1:8000/api/stream?{}",
        req.uri().query().unwrap_or("")
    );
    let client = hyper::upgrade::on(req);
    let trade = Arc::clone(trade);
    tokio::spawn(async move {
        let Ok(socket) = client.await else { return };
        let browser =
            WebSocketStream::from_raw_socket(TokioIo::new(socket), Role::Server, None).await;
        relay(browser, trade, owner, url).await;
    });
    Some(handshake)
}

async fn relay<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    mut browser: WebSocketStream<S>,
    trade: Arc<Trade>,
    owner: String,
    url: String,
) {
    let config = WebSocketConfig::default()
        .max_message_size(Some(1 << 20))
        .max_frame_size(Some(1 << 20));
    if let Ok(Ok((mut source, _))) = timeout(
        Duration::from_secs(10),
        connect_async_with_config(url, Some(config), false),
    )
    .await
    {
        // The old market client sends a heartbeat every 20 s with 20 s for its pong.
        let period = Duration::from_secs(20);
        let mut heartbeat = interval_at(Instant::now() + period, period);
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut serial = 0u64;
        let mut outstanding = None;
        loop {
            tokio::select! {
                packet = source.next() => match packet {
                    Some(Ok(Message::Text(data))) => {
                        if !trade.operator_valid(&owner).await || browser.send(Message::Text(data)).await.is_err() {break;}
                    }
                    Some(Ok(Message::Ping(_))) => {if source.flush().await.is_err(){break;}}
                    Some(Ok(Message::Pong(pong))) => {
                        if pong.as_ref() == serial.to_be_bytes() {outstanding=None;}
                    }
                    Some(Ok(Message::Frame(_))) => {}
                    _ => break,
                },
                packet = browser.next() => match packet {
                    Some(Ok(Message::Ping(_))) => {if browser.flush().await.is_err(){break;}}
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    // Browser payloads never become market subscription commands.
                    _ => {}
                },
                _ = heartbeat.tick() => {
                    if outstanding.is_some() {break;}
                    serial=serial.wrapping_add(1);
                    if source.send(Message::Ping(serial.to_be_bytes().to_vec().into())).await.is_err(){break;}
                    outstanding=Some(serial);
                }
            }
        }
    }
    let _ = browser
        .close(Some(CloseFrame {
            code: CloseCode::Away,
            reason: "".into(),
        }))
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use nas_market_trading::session_store::SessionStore;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn browser_commands_stay_local_and_revocation_stops_the_next_quote() {
        let root = tempfile::tempdir().unwrap();
        let mut state = SessionStore::create(root.path()).unwrap();
        let socket = root.path().join("trade.sock");
        std::fs::write(
            socket.with_extension("json"),
            serde_json::to_vec(&serde_json::json!({
                "peer_header":"x-test-peer","public_origin":"","credential_root":root.path()
            }))
            .unwrap(),
        )
        .unwrap();
        let trade = Arc::new(Trade::load(socket).unwrap());
        let owner = gateway::owner("synthetic-session");
        state
            .update(|s| s.replace(owner.clone(), "synthetic-csrf".into(), 4e9))
            .unwrap();
        let (left, right) = tokio::io::duplex(4096);
        let server = WebSocketStream::from_raw_socket(left, Role::Server, None).await;
        let mut browser = WebSocketStream::from_raw_socket(right, Role::Client, None).await;
        let feed = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let target = format!(
            "ws://{}/api/stream?symbol=US.SPY",
            feed.local_addr().unwrap()
        );
        let bridge = tokio::spawn(relay(server, trade, owner.clone(), target));
        let (incoming, _) = feed.accept().await.unwrap();
        let mut upstream = tokio_tungstenite::accept_hdr_async(
            incoming,
            |request: &tokio_tungstenite::tungstenite::handshake::server::Request, reply| {
                assert_eq!(request.uri(), "/api/stream?symbol=US.SPY");
                for header in ["cookie", "authorization", "origin", "x-csrf-token"] {
                    assert!(!request.headers().contains_key(header));
                }
                Ok(reply)
            },
        )
        .await
        .unwrap();
        browser
            .send(Message::text("ignored subscription command"))
            .await
            .unwrap();
        browser
            .send(Message::Ping(vec![1, 2].into()))
            .await
            .unwrap();
        assert_eq!(
            browser.next().await.unwrap().unwrap(),
            Message::Pong(vec![1, 2].into())
        );
        upstream.send(Message::Ping(vec![7].into())).await.unwrap();
        assert_eq!(
            upstream.next().await.unwrap().unwrap(),
            Message::Pong(vec![7].into())
        );
        upstream.send(Message::text("first quote")).await.unwrap();
        assert_eq!(
            browser.next().await.unwrap().unwrap(),
            Message::text("first quote")
        );
        state.update(|s| s.revoke(&owner)).unwrap();
        upstream
            .send(Message::text("after revocation"))
            .await
            .unwrap();
        assert!(
            matches!(browser.next().await.unwrap().unwrap(),Message::Close(Some(frame)) if frame.code==CloseCode::Away)
        );
        bridge.await.unwrap();
    }
}
