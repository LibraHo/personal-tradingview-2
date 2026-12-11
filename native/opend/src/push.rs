//! Qot_UpdateKL (3007). Each event contains one security, period and adjustment.
use super::{kline::WireBar, snapshot::Security};
use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct Update {
    #[prost(int32, tag = "1")]
    pub adjustment: i32,
    #[prost(int32, tag = "2")]
    pub period: i32,
    #[prost(message, required, tag = "3")]
    pub security: Security,
    #[prost(message, repeated, tag = "4")]
    pub rows: Vec<WireBar>,
    #[prost(string, optional, tag = "5")]
    pub name: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
struct Response {
    #[prost(int32, optional, tag = "1", default = "-400")]
    status: Option<i32>,
    #[prost(string, tag = "2")]
    detail: String,
    #[prost(message, optional, tag = "4")]
    update: Option<Update>,
}

pub fn decode(body: &[u8]) -> Result<Result<Update, String>, prost::DecodeError> {
    let response = Response::decode(body)?;
    if response.status() != 0 {
        Ok(Err(response.detail))
    } else {
        Ok(Ok(response.update.unwrap_or_default()))
    }
}
