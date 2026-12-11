//! Trd_GetOrderFillList and Trd_GetHistoryOrderFillList, limited to US executions.
use crate::positions::Header;
use prost::Message;
#[derive(Clone, PartialEq, Message)]
struct Filter {
    #[prost(string, optional, tag = "3")]
    start: Option<String>,
    #[prost(string, optional, tag = "4")]
    end: Option<String>,
    #[prost(int32, required, tag = "6")]
    market: i32,
}
#[derive(Clone, PartialEq, Message)]
struct Query {
    #[prost(message, required, tag = "1")]
    header: Header,
    #[prost(message, required, tag = "2")]
    filter: Filter,
    #[prost(bool, optional, tag = "3")]
    refresh: Option<bool>,
}
#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(message, required, tag = "1")]
    query: Query,
}
pub fn request(header: Header, interval: Option<(String, String)>) -> Vec<u8> {
    let refresh = interval.is_none().then_some(true);
    let (start, end) = interval.unzip();
    Request {
        query: Query {
            header,
            filter: Filter {
                start,
                end,
                market: 2,
            },
            refresh,
        },
    }
    .encode_to_vec()
}
#[derive(Clone, PartialEq, Message)]
pub struct Page {
    #[prost(message, repeated, tag = "2")]
    pub fills: Vec<Fill>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Fill {
    #[prost(int32, optional, tag = "1")]
    pub side: Option<i32>,
    #[prost(uint64, required, tag = "2")]
    pub id: u64,
    #[prost(string, optional, tag = "5")]
    pub order: Option<String>,
    #[prost(string, required, tag = "6")]
    pub code: String,
    #[prost(string, required, tag = "7")]
    pub name: String,
    #[prost(double, required, tag = "8")]
    pub qty: f64,
    #[prost(double, required, tag = "9")]
    pub price: f64,
    #[prost(string, required, tag = "10")]
    pub created: String,
    #[prost(int32, optional, tag = "11")]
    pub broker: Option<i32>,
    #[prost(string, optional, tag = "12")]
    pub broker_name: Option<String>,
    #[prost(int32, required, tag = "13")]
    pub security_market: i32,
    #[prost(int32, optional, tag = "16")]
    pub status: Option<i32>,
    #[prost(int32, optional, tag = "17")]
    pub market: Option<i32>,
    #[prost(int32, optional, tag = "18")]
    pub japan: Option<i32>,
}
pub fn status(n: Option<i32>) -> &'static str {
    match n {
        Some(0) => "OK",
        Some(1) => "CANCELLED",
        Some(2) => "CHANGED",
        Some(3) => "PAYOUT",
        _ => "N/A",
    }
}
