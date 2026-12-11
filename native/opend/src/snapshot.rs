//! Selected fields of Qot_GetSecuritySnapshot (3203) for watchlist quotes.
//! Trading and derivative queries use additional fields and do not use this projection.
use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct Security {
    #[prost(int32, tag = "1")]
    pub market: i32,
    #[prost(string, tag = "2")]
    pub code: String,
}
#[derive(Clone, PartialEq, Message)]
pub struct SessionQuote {
    #[prost(double, optional, tag = "1")]
    pub price: Option<f64>,
    #[prost(double, optional, tag = "7")]
    pub change: Option<f64>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Quote {
    #[prost(message, optional, tag = "1")]
    pub security: Option<Security>,
    #[prost(string, tag = "7")]
    pub time: String,
    #[prost(double, tag = "11")]
    pub previous: f64,
    #[prost(double, tag = "12")]
    pub last: f64,
    #[prost(message, optional, tag = "37")]
    pub pre: Option<SessionQuote>,
    #[prost(message, optional, tag = "38")]
    pub after: Option<SessionQuote>,
    #[prost(string, optional, tag = "41")]
    pub name: Option<String>,
    #[prost(message, optional, tag = "42")]
    pub overnight: Option<SessionQuote>,
}
#[derive(Clone, PartialEq, Message)]
struct Item {
    #[prost(message, optional, tag = "1")]
    basic: Option<Quote>,
}
#[derive(Clone, PartialEq, Message)]
struct Results {
    #[prost(message, repeated, tag = "1")]
    items: Vec<Item>,
}
#[derive(Clone, PartialEq, Message)]
struct Response {
    #[prost(int32, optional, tag = "1", default = "-400")]
    status: Option<i32>,
    #[prost(string, optional, tag = "2")]
    detail: Option<String>,
    #[prost(message, optional, tag = "4")]
    results: Option<Results>,
}
pub fn decode(data: &[u8]) -> Result<Result<Vec<Quote>, String>, prost::DecodeError> {
    let response = Response::decode(data)?;
    if response.status() != 0 {
        return Ok(Err(response.detail.unwrap_or_default()));
    }
    Ok(Ok(response
        .results
        .unwrap_or_default()
        .items
        .into_iter()
        .map(|r| r.basic.unwrap_or_default())
        .collect()))
}
