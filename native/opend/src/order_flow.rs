//! Read-only order book, ticker and single-security market state wire projections.
use crate::snapshot::{Header, Security};
use prost::Message;

#[derive(Clone, PartialEq, Message)]
struct Query {
    #[prost(message, required, tag = "1")]
    security: Security,
    // Book and ticker queries require count. A singleton Qot_GetMarketState
    // uses the same security/header encoding and omits count.
    #[prost(int32, optional, tag = "2")]
    count: Option<i32>,
    #[prost(message, optional, tag = "100")]
    header: Option<Header>,
}

#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(message, required, tag = "1")]
    query: Query,
}

pub fn request(security: Security, count: Option<i32>, firm: Option<i32>) -> Vec<u8> {
    Request {
        query: Query {
            security,
            count,
            header: firm.map(|id| Header { firm: Some(id) }),
        },
    }
    .encode_to_vec()
}

#[derive(Clone, PartialEq, Message)]
struct Response<P: Message + Default + std::fmt::Debug> {
    #[prost(int32, optional, tag = "1", default = "-400")]
    status: Option<i32>,
    #[prost(string, tag = "2")]
    detail: String,
    #[prost(message, optional, tag = "4")]
    page: Option<P>,
}

pub fn decode<P: Message + Default + std::fmt::Debug>(
    data: &[u8],
) -> Result<Result<P, String>, prost::DecodeError> {
    let response = Response::<P>::decode(data)?;
    Ok(if response.status() == 0 {
        Ok(response.page.unwrap_or_default())
    } else {
        Err(response.detail)
    })
}

#[derive(Clone, PartialEq, Message)]
pub struct Book {
    #[prost(message, optional, tag = "1")]
    pub security: Option<Security>,
    #[prost(message, repeated, tag = "2")]
    pub asks: Vec<Level>,
    #[prost(message, repeated, tag = "3")]
    pub bids: Vec<Level>,
    #[prost(string, tag = "4")]
    pub bid_time: String,
    #[prost(string, tag = "6")]
    pub ask_time: String,
    #[prost(string, optional, tag = "8")]
    pub name: Option<String>,
    #[prost(int32, optional, tag = "9")]
    pub kind: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Level {
    #[prost(double, tag = "1")]
    pub price: f64,
    #[prost(int64, tag = "2")]
    pub volume: i64,
    #[prost(int32, tag = "3")]
    pub count: i32,
    #[prost(message, repeated, tag = "4")]
    pub orders: Vec<Order>,
    #[prost(double, optional, tag = "5")]
    pub fractional_volume: Option<f64>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Order {
    #[prost(int64, tag = "1")]
    pub id: i64,
    #[prost(int64, tag = "2")]
    pub volume: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct Trades {
    #[prost(message, repeated, tag = "2")]
    pub ticks: Vec<Tick>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Tick {
    #[prost(string, tag = "1")]
    pub time: String,
    #[prost(int64, tag = "2")]
    pub sequence: i64,
    #[prost(int32, optional, tag = "3")]
    pub direction: Option<i32>,
    #[prost(double, tag = "4")]
    pub price: f64,
    #[prost(int64, tag = "5")]
    pub volume: i64,
    #[prost(double, tag = "6")]
    pub turnover: f64,
    #[prost(int32, optional, tag = "8")]
    pub kind: Option<i32>,
    #[prost(double, optional, tag = "12")]
    pub fractional_volume: Option<f64>,
}


#[derive(Clone, PartialEq, Message)]
pub struct MarketStates {
    #[prost(message, repeated, tag = "1")]
    pub items: Vec<MarketInfo>,
}

#[derive(Clone, PartialEq, Message)]
pub struct MarketInfo {
    #[prost(int32, optional, tag = "3")]
    pub state: Option<i32>,
}
