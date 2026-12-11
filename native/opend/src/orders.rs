//! Trd_GetOrderList for the broker's US order list, preserving protobuf field presence.
use crate::{
    positions::{Header, MarketFilter},
    snapshot::Security,
};
use prost::Message;

#[derive(Clone, PartialEq, Message)]
struct Query {
    #[prost(message, required, tag = "1")]
    header: Header,
    #[prost(message, required, tag = "2")]
    filter: MarketFilter,
    #[prost(bool, optional, tag = "4")]
    refresh: Option<bool>,
}
#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(message, required, tag = "1")]
    query: Query,
}
pub fn request(header: Header, refresh: bool, id: Option<String>) -> Vec<u8> {
    Request {
        query: Query {
            header,
            filter: MarketFilter {
                market: if id.is_some() { 0 } else { 2 },
                orders: id.filter(|s| !s.is_empty()).into_iter().collect(),
            },
            refresh: refresh.then_some(true),
        },
    }
    .encode_to_vec()
}
#[derive(Clone, PartialEq, Message)]
pub struct Page {
    #[prost(message, repeated, tag = "2")]
    pub orders: Vec<Order>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Leg {
    #[prost(message, required, tag = "1")]
    pub security: Security,
    #[prost(int32, optional, tag = "2")]
    pub side: Option<i32>,
    #[prost(double, optional, tag = "3")]
    pub ratio: Option<f64>,
    #[prost(uint64, optional, tag = "4")]
    pub position: Option<u64>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Order {
    #[prost(int32, optional, tag = "1")]
    pub side: Option<i32>,
    #[prost(int32, optional, tag = "2")]
    pub kind: Option<i32>,
    #[prost(int32, optional, tag = "3")]
    pub status: Option<i32>,
    #[prost(string, tag = "5")]
    pub id: String,
    #[prost(string, tag = "6")]
    pub code: String,
    #[prost(string, tag = "7")]
    pub name: String,
    #[prost(double, tag = "8")]
    pub quantity: f64,
    #[prost(double, tag = "9")]
    pub price: f64,
    #[prost(string, tag = "10")]
    pub created: String,
    #[prost(string, tag = "11")]
    pub updated: String,
    #[prost(double, tag = "12")]
    pub filled: f64,
    #[prost(double, tag = "13")]
    pub average: f64,
    #[prost(string, tag = "14")]
    pub error: String,
    #[prost(int32, tag = "15")]
    pub security_market: i32,
    #[prost(string, tag = "18")]
    pub remark: String,
    #[prost(int32, optional, tag = "19")]
    pub time_in_force: Option<i32>,
    #[prost(bool, optional, tag = "20")]
    pub outside_hours: Option<bool>,
    #[prost(double, optional, tag = "21")]
    pub aux_price: Option<f64>,
    #[prost(int32, optional, tag = "22")]
    pub trail_type: Option<i32>,
    #[prost(double, optional, tag = "23")]
    pub trail_value: Option<f64>,
    #[prost(double, optional, tag = "24")]
    pub trail_spread: Option<f64>,
    #[prost(int32, optional, tag = "25")]
    pub currency: Option<i32>,
    #[prost(int32, optional, tag = "26")]
    pub market: Option<i32>,
    #[prost(int32, optional, tag = "27")]
    pub session: Option<i32>,
    #[prost(int32, optional, tag = "28")]
    pub japan_type: Option<i32>,
    #[prost(string, optional, tag = "29")]
    pub expires: Option<String>,
    #[prost(double, optional, tag = "30")]
    pub amount: Option<f64>,
    #[prost(int32, optional, tag = "31")]
    pub strategy: Option<i32>,
    #[prost(message, repeated, tag = "32")]
    pub legs: Vec<Leg>,
}

pub fn side(value: Option<i32>) -> &'static str {
    match value {
        Some(1) => "BUY",
        Some(2) => "SELL",
        Some(3) => "SELL_SHORT",
        Some(4) => "BUY_BACK",
        _ => "N/A",
    }
}

pub fn order_type(value: Option<i32>) -> &'static str {
    match value {
        Some(1) => "NORMAL",
        Some(2) => "MARKET",
        Some(5) => "ABSOLUTE_LIMIT",
        Some(6) => "AUCTION",
        Some(7) => "AUCTION_LIMIT",
        Some(8) => "SPECIAL_LIMIT",
        Some(9) => "SPECIAL_LIMIT_ALL",
        Some(10) => "STOP",
        Some(11) => "STOP_LIMIT",
        Some(12) => "MARKET_IF_TOUCHED",
        Some(13) => "LIMIT_IF_TOUCHED",
        Some(14) => "TRAILING_STOP",
        Some(15) => "TRAILING_STOP_LIMIT",
        Some(16) => "TWAP",
        Some(17) => "TWAP_LIMIT",
        Some(18) => "VWAP",
        Some(19) => "VWAP_LIMIT",
        _ => "N/A",
    }
}

pub fn status(value: Option<i32>) -> &'static str {
    match value {
        Some(0) => "UNSUBMITTED",
        Some(1) => "WAITING_SUBMIT",
        Some(2) => "SUBMITTING",
        Some(3) => "SUBMIT_FAILED",
        Some(4) => "TIMEOUT",
        Some(5) => "SUBMITTED",
        Some(10) => "FILLED_PART",
        Some(11) => "FILLED_ALL",
        Some(12) => "CANCELLING_PART",
        Some(13) => "CANCELLING_ALL",
        Some(14) => "CANCELLED_PART",
        Some(15) => "CANCELLED_ALL",
        Some(21) => "FAILED",
        Some(22) => "DISABLED",
        Some(23) => "DELETED",
        Some(24) => "FILL_CANCELLED",
        _ => "N/A",
    }
}

pub fn time_in_force(value: Option<i32>) -> &'static str {
    match value {
        Some(0) => "DAY",
        Some(1) => "GTC",
        Some(2) => "IOC",
        Some(3) => "GTD",
        _ => "N/A",
    }
}

pub fn trail_type(value: Option<i32>) -> &'static str {
    match value {
        Some(1) => "RATIO",
        Some(2) => "AMOUNT",
        _ => "N/A",
    }
}

pub fn session(value: Option<i32>) -> &'static str {
    match value {
        Some(1) => "RTH",
        Some(2) => "ETH",
        Some(3) => "ALL",
        Some(4) => "OVERNIGHT",
        _ => "N/A",
    }
}

pub fn quote_market(value: Option<i32>) -> &'static str {
    match value {
        Some(1) => "HK",
        Some(2) => "HK_FUTURE",
        Some(11) => "US",
        Some(21) => "SH",
        Some(22) => "SZ",
        Some(31) => "SG",
        Some(41) => "JP",
        Some(51) => "AU",
        Some(61) => "MY",
        Some(71) => "CA",
        Some(81) => "FX",
        Some(91) => "CC",
        Some(101) => "EC",
        _ => "N/A",
    }
}
