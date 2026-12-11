//! Trd_GetMaxTrdQtys returns the broker's limits used by preview and order rechecks.
use crate::positions::Header;
use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct Request {
    #[prost(message, required, tag = "1")]
    pub query: Query,
}
#[derive(Clone, PartialEq, Message)]
pub struct Query {
    #[prost(message, required, tag = "1")]
    pub header: Header,
    #[prost(int32, required, tag = "2")]
    pub kind: i32,
    #[prost(string, required, tag = "3")]
    pub code: String,
    #[prost(double, required, tag = "4")]
    pub price: f64,
    #[prost(bool, required, tag = "6")]
    pub adjust: bool,
    #[prost(int32, required, tag = "8")]
    pub security_market: i32,
    #[prost(string, optional, tag = "9")]
    pub order_id: Option<String>,
    #[prost(int32, required, tag = "10")]
    pub session: i32,
}
#[derive(Clone, PartialEq, Message)]
pub struct Page {
    #[prost(message, tag = "2")]
    pub limits: Option<Limits>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Limits {
    #[prost(double, tag = "1")]
    pub cash_buy: f64,
    #[prost(double, optional, tag = "2")]
    pub margin_buy: Option<f64>,
    #[prost(double, tag = "3")]
    pub position_sell: f64,
    #[prost(double, optional, tag = "4")]
    pub sell_short: Option<f64>,
    #[prost(double, optional, tag = "5")]
    pub buy_back: Option<f64>,
    #[prost(double, optional, tag = "6")]
    pub long_margin: Option<f64>,
    #[prost(double, optional, tag = "7")]
    pub short_margin: Option<f64>,
    #[prost(int32, optional, tag = "8")]
    pub session: Option<i32>,
}
impl Query {
    pub fn request(self) -> Vec<u8> {
        Request { query: self }.encode_to_vec()
    }
}
