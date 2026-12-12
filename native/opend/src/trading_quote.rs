//! Fields used for stock/ETF and option ticket quotes, separate from the watchlist projection.
use crate::snapshot::{Header, Security};
use prost::Message;
#[derive(Clone, PartialEq, Message)]
struct StaticQuery {
    #[prost(int32, required, tag = "1")]
    market: i32,
    #[prost(int32, required, tag = "2")]
    kind: i32,
    #[prost(message, repeated, tag = "3")]
    codes: Vec<Security>,
    #[prost(message, optional, tag = "100")]
    header: Option<Header>,
}
#[derive(Clone, PartialEq, Message)]
struct StaticRequest {
    #[prost(message, required, tag = "1")]
    query: StaticQuery,
}
pub fn static_request(code: Security, firm: Option<i32>) -> Vec<u8> {
    static_batch(0, 0, vec![code], firm)
}
/// Query one directory by market and kind, or a set of explicit securities.
pub fn static_batch(market: i32, kind: i32, codes: Vec<Security>, firm: Option<i32>) -> Vec<u8> {
    StaticRequest {
        query: StaticQuery {
            market,
            kind,
            codes,
            header: firm.map(|v| Header { firm: Some(v) }),
        },
    }
    .encode_to_vec()
}
#[derive(Clone, PartialEq, Message)]
pub struct StaticPage {
    #[prost(message, repeated, tag = "1")]
    pub rows: Vec<StaticInfo>,
}
#[derive(Clone, PartialEq, Message)]
pub struct StaticInfo {
    #[prost(message, required, tag = "1")]
    pub basic: crate::options::Basic,
}
#[derive(Clone, PartialEq, Message)]
pub struct SnapshotPage {
    #[prost(message, repeated, tag = "1")]
    pub rows: Vec<Snapshot>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Snapshot {
    #[prost(message, required, tag = "1")]
    pub basic: Basic,
    #[prost(message, required, tag = "3")]
    pub warrant: Warrant,
    #[prost(message, required, tag = "4")]
    pub terms: Terms,
}
#[derive(Clone, PartialEq, Message)]
pub struct Warrant {
    #[prost(message, required, tag = "6")]
    pub owner: Security,
}
#[derive(Clone, PartialEq, Message)]
pub struct Basic {
    #[prost(message, required, tag = "1")]
    pub security: Security,
    #[prost(int32, required, tag = "2")]
    pub kind: i32,
    #[prost(int32, required, tag = "5")]
    pub lot: i32,
    #[prost(string, required, tag = "7")]
    pub updated: String,
    #[prost(double, required, tag = "12")]
    pub last: f64,
    #[prost(double, optional, tag = "18")]
    pub ask: Option<f64>,
    #[prost(double, optional, tag = "19")]
    pub bid: Option<f64>,
    #[prost(string, optional, tag = "41")]
    pub name: Option<String>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Terms {
    #[prost(int32, optional, tag = "1")]
    pub kind: Option<i32>,
    #[prost(message, required, tag = "2")]
    pub owner: Security,
    #[prost(string, required, tag = "3")]
    pub expiry: String,
    #[prost(double, required, tag = "4")]
    pub strike: f64,
    #[prost(double, optional, tag = "21")]
    pub multiplier: Option<f64>,
    #[prost(double, required, tag = "22")]
    pub size: f64,
}
