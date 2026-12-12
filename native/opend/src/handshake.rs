//! InitConnect (1001) and KeepAlive (1004) for a connection to the independent OpenD service.
use prost::Message;

#[derive(Clone, PartialEq, Message)]
struct InitRequest {
    #[prost(message, required, tag = "1")]
    hello: Hello,
}

#[derive(Clone, PartialEq, Message)]
struct Hello {
    #[prost(int32, required, tag = "1")]
    version: i32,
    #[prost(string, required, tag = "2")]
    client: String,
    #[prost(bool, optional, tag = "3")]
    notify: Option<bool>,
    #[prost(int32, optional, tag = "4")]
    cipher: Option<i32>,
    #[prost(int32, optional, tag = "5")]
    push_format: Option<i32>,
    #[prost(string, optional, tag = "6")]
    language: Option<String>,
    #[prost(int32, optional, tag = "7")]
    ai_type: Option<i32>,
}

pub fn init_request(
    version: i32,
    client: String,
    notify: bool,
    encrypted: bool,
    format: i32,
    ai_type: i32,
) -> Vec<u8> {
    InitRequest {
        hello: Hello {
            version,
            client,
            notify: Some(notify),
            cipher: Some(if encrypted { 2 } else { -1 }),
            push_format: Some(format),
            language: Some("Python".into()),
            ai_type: Some(ai_type),
        },
    }
    .encode_to_vec()
}

#[derive(Clone, PartialEq, Message)]
pub struct InitReply {
    #[prost(int32, optional, tag = "1", default = "-400")]
    pub status: Option<i32>,
    #[prost(string, optional, tag = "2")]
    pub message: Option<String>,
    #[prost(message, optional, tag = "4")]
    pub session: Option<Session>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Session {
    #[prost(int32, tag = "1")]
    pub version: i32,
    #[prost(uint64, tag = "2")]
    pub user: u64,
    #[prost(uint64, tag = "3")]
    pub connection: u64,
    #[prost(string, tag = "4")]
    pub key: String,
    #[prost(int32, tag = "5")]
    pub interval: i32,
    #[prost(string, optional, tag = "6")]
    pub iv: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
struct Heartbeat {
    #[prost(int64, required, tag = "1")]
    time: i64,
}
#[derive(Clone, PartialEq, Message)]
struct KeepRequest {
    #[prost(message, required, tag = "1")]
    query: Heartbeat,
}
#[derive(Clone, PartialEq, Message)]
pub struct KeepReply {
    #[prost(int32, optional, tag = "1", default = "-400")]
    pub status: Option<i32>,
    #[prost(string, optional, tag = "2")]
    pub message: Option<String>,
    #[prost(message, optional, tag = "4")]
    response: Option<Heartbeat>,
}

pub fn keep_request(time: i64) -> Vec<u8> {
    KeepRequest {
        query: Heartbeat { time },
    }
    .encode_to_vec()
}
pub fn init_reply(bytes: &[u8]) -> Result<Session, String> {
    let reply = InitReply::decode(bytes).map_err(|e| e.to_string())?;
    if reply.status() != 0 {
        return Err(reply.message.unwrap_or_default());
    }
    reply.session.ok_or("rsp_pb error".to_owned())
}
pub fn keep_reply(bytes: &[u8]) -> Result<i64, String> {
    let reply = KeepReply::decode(bytes).map_err(|e| e.to_string())?;
    if reply.status() != 0 {
        return Err(reply.message.unwrap_or_default());
    }
    Ok(reply.response.map_or(0, |s| s.time))
}
