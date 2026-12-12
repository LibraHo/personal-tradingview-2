//! Public chart socket. Only subscription parameters cross the local provider socket.
use crate::chart_http::{full, Body};
use futures_util::{SinkExt, StreamExt};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::{io, path::Path, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines},
    net::UnixStream,
    time::timeout,
};
use tokio_tungstenite::{
    tungstenite::{
        handshake::server::create_response_with_body,
        protocol::{frame::coding::CloseCode, CloseFrame, Role, WebSocketConfig},
        Message,
    },
    WebSocketStream,
};

fn rejected(code: StatusCode) -> Response<Body> {
    let mut response = Response::new(full(""));
    *response.status_mut() = code;
    response
}

type Frames = Lines<BufReader<UnixStream>>;
async fn subscribe(socket: &Path, query: &str) -> io::Result<(Frames, Option<String>)> {
    let mut fields = ["".to_owned(), "".to_owned(), "all".to_owned()];
    for (name, value) in form_urlencoded::parse(query.as_bytes()) {
        match name.as_ref() {
            "symbol" => fields[0] = value.into_owned(),
            "period" => fields[1] = value.into_owned(),
            "mode" => fields[2] = value.into_owned(),
            _ => {}
        }
    }
    let mut provider = UnixStream::connect(socket.with_file_name("quote-stream.sock")).await?;
    let request = serde_json::to_vec(&fields)?;
    if request.len() > nas_market_trading::worker_protocol::MAX_REQUEST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "subscription too large",
        ));
    }
    provider.write_u32(request.len() as u32).await?;
    provider.write_all(&request).await?;
    let mut frames = BufReader::new(provider).lines();
    let response = frames.next_line().await?;
    Ok((frames, response))
}

pub async fn upgrade(req: &mut Request<Body>, socket: &Path, trusted: bool) -> Response<Body> {
    if !trusted {
        return rejected(StatusCode::FORBIDDEN);
    }
    let Ok(handshake) = create_response_with_body(req, || full("")) else {
        return rejected(StatusCode::BAD_REQUEST);
    };
    // Validate the market key in the same Rust adapter as history requests,
    // before accepting the WebSocket. Pre-accept close maps to HTTP 403.
    let pending = subscribe(socket, req.uri().query().unwrap_or_default());
    let source = match timeout(Duration::from_secs(10), pending).await {
        Ok(Ok((source, Some(reply)))) if reply == "A" => source,
        Ok(Ok((_, Some(reply)))) if reply == "C1008" => return rejected(StatusCode::FORBIDDEN),
        _ => return rejected(StatusCode::BAD_GATEWAY),
    };
    let client = hyper::upgrade::on(req);
    tokio::spawn(async move {
        let Ok(socket) = client.await else { return };
        let config = WebSocketConfig::default()
            .max_message_size(Some(1 << 20))
            .max_frame_size(Some(1 << 20));
        let browser =
            WebSocketStream::from_raw_socket(TokioIo::new(socket), Role::Server, Some(config))
                .await;
        serve(browser, source).await;
    });
    handshake
}

async fn serve<S: AsyncRead + AsyncWrite + Unpin>(
    mut browser: WebSocketStream<S>,
    mut source: Frames,
) {
    let code = loop {
        tokio::select! {
            packet=browser.next()=>match packet {
                Some(Ok(Message::Ping(_)))=>if browser.flush().await.is_err(){return},
                Some(Ok(Message::Close(_)))=>{let _=browser.flush().await;return},
                Some(Err(_))|None=>return,
                _=>{} // A browser cannot modify a subscription once accepted.
            },
            packet=source.next_line()=>{
                let Ok(Some(frame))=packet else {break CloseCode::Away};
                if let Some(payload)=frame.strip_prefix('M'){
                    if !matches!(timeout(Duration::from_secs(25),browser.send(Message::Text(payload.into()))).await,Ok(Ok(()))){return}
                }else{
                    break match frame.as_str(){
                        "C1000"=>CloseCode::Normal,
                        "C1008"=>CloseCode::Policy,
                        _=>CloseCode::Error,
                    }
                }
            }
        }
    };
    drop(source);
    let _ = browser
        .close(Some(CloseFrame {
            code,
            reason: "".into(),
        }))
        .await;
}
