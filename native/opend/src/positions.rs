//! Trd_GetPositionList for the broker's all-positions US securities query.
use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct Header {
    #[prost(int32, required, tag = "1")]
    pub environment: i32,
    #[prost(uint64, required, tag = "2")]
    pub account: u64,
    #[prost(int32, required, tag = "3")]
    pub market: i32,
    #[prost(int32, optional, tag = "4")]
    pub japan_type: Option<i32>,
}
#[derive(Clone, PartialEq, Message)]
pub(crate) struct MarketFilter {
    #[prost(string, repeated, tag = "5")]
    pub(crate) orders: Vec<String>,
    #[prost(int32, required, tag = "6")]
    pub(crate) market: i32,
}
#[derive(Clone, PartialEq, Message)]
struct Query {
    #[prost(message, required, tag = "1")]
    header: Header,
    #[prost(message, required, tag = "2")]
    filter: MarketFilter,
    #[prost(bool, required, tag = "5")]
    refresh: bool,
    #[prost(int32, required, tag = "6")]
    asset_category: i32,
    #[prost(int32, required, tag = "7")]
    currency: i32,
    #[prost(bool, required, tag = "8")]
    strategy_view: bool,
}
#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(message, required, tag = "1")]
    query: Query,
}

pub fn request(header: Header) -> Vec<u8> {
    Request {
        query: Query {
            header,
            filter: MarketFilter {
                orders: vec![],
                market: 2,
            },
            refresh: true,
            asset_category: 0,
            currency: 2,
            strategy_view: false,
        },
    }
    .encode_to_vec()
}

#[derive(Clone, PartialEq, Message)]
pub struct Page {
    #[prost(message, repeated, tag = "2")]
    pub positions: Vec<Position>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Position {
    #[prost(uint64, tag = "1")]
    pub id: u64,
    #[prost(int32, optional, tag = "2")]
    pub side: Option<i32>,
    #[prost(string, tag = "3")]
    pub code: String,
    #[prost(string, tag = "4")]
    pub name: String,
    #[prost(double, tag = "5")]
    pub quantity: f64,
    #[prost(double, tag = "6")]
    pub sellable: f64,
    #[prost(double, tag = "7")]
    pub price: f64,
    #[prost(double, optional, tag = "8")]
    pub cost: Option<f64>,
    #[prost(double, tag = "9")]
    pub market_value: f64,
    #[prost(double, optional, tag = "10")]
    pub profit: Option<f64>,
    #[prost(double, optional, tag = "11")]
    pub ratio: Option<f64>,
    #[prost(int32, tag = "12")]
    pub security_market: i32,
    #[prost(double, optional, tag = "21")]
    pub day_profit: Option<f64>,
    #[prost(double, optional, tag = "22")]
    pub day_trade_value: Option<f64>,
    #[prost(double, optional, tag = "23")]
    pub day_buy_value: Option<f64>,
    #[prost(double, optional, tag = "24")]
    pub day_buy_quantity: Option<f64>,
    #[prost(double, optional, tag = "25")]
    pub day_sell_value: Option<f64>,
    #[prost(double, optional, tag = "26")]
    pub day_sell_quantity: Option<f64>,
    #[prost(double, optional, tag = "28")]
    pub unrealized: Option<f64>,
    #[prost(double, optional, tag = "29")]
    pub realized: Option<f64>,
    #[prost(int32, optional, tag = "30")]
    pub currency: Option<i32>,
    #[prost(int32, optional, tag = "31")]
    pub market: Option<i32>,
    #[prost(double, optional, tag = "32")]
    pub diluted_cost: Option<f64>,
    #[prost(double, optional, tag = "33")]
    pub average_cost: Option<f64>,
    #[prost(double, optional, tag = "34")]
    pub average_ratio: Option<f64>,
    #[prost(uint64, optional, tag = "35")]
    pub combo: Option<u64>,
    #[prost(int32, optional, tag = "36")]
    pub strategy: Option<i32>,
    #[prost(int32, optional, tag = "37")]
    pub kind: Option<i32>,
    #[prost(uint64, optional, tag = "38")]
    pub account: Option<u64>,
    #[prost(int32, optional, tag = "39")]
    pub japan_type: Option<i32>,
    #[prost(double, optional, tag = "40")]
    pub payout: Option<f64>,
}
pub fn security_market(id: i32) -> &'static str {
    match id {
        1 => "HK",
        2 => "US",
        31 => "SH",
        32 => "SZ",
        41 => "SG",
        51 => "JP",
        61 => "AU",
        71 => "MY",
        81 => "CA",
        91 => "FX",
        101 => "CC",
        111 => "EC",
        _ => "N/A",
    }
}
pub fn currency(id: Option<i32>) -> &'static str {
    match id {
        Some(1) => "HKD",
        Some(2) => "USD",
        Some(3) => "CNH",
        Some(4) => "JPY",
        Some(5) => "SGD",
        Some(6) => "AUD",
        Some(7) => "CAD",
        Some(8) => "MYR",
        Some(9) => "NZD",
        _ => "N/A",
    }
}
pub fn strategy(id: Option<i32>) -> &'static str {
    match id {
        Some(0) => "NONE",
        Some(1) => "SINGLE",
        Some(2) => "COVERED",
        Some(4) => "SPREAD",
        Some(6) => "STRADDLE",
        Some(7) => "STRANGLE",
        Some(8) => "COLLAR",
        Some(9) => "BUTTERFLY",
        Some(11) => "CONDOR",
        Some(13) => "IRON_BUTTERFLY",
        Some(14) => "IRON_CONDOR",
        Some(15) => "CALENDAR_SPREAD",
        Some(16) => "DIAGONAL_SPREAD",
        Some(100) => "CUSTOM",
        _ => "N/A",
    }
}
