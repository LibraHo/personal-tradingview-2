//! Trd_GetFunds account and per-currency balances.
use crate::positions::Header;
use prost::Message;

#[derive(Clone, PartialEq, Message)]
struct Query {
    #[prost(message, required, tag = "1")]
    header: Header,
    #[prost(int32, required, tag = "3")]
    currency: i32,
    #[prost(int32, required, tag = "4")]
    asset_category: i32,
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
            currency: 2,
            asset_category: 0,
        },
    }
    .encode_to_vec()
}
#[derive(Clone, PartialEq, Message)]
pub struct Page {
    #[prost(message, optional, tag = "2")]
    pub funds: Option<Funds>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Cash {
    #[prost(int32, tag = "1")]
    pub currency: i32,
    #[prost(double, tag = "2")]
    pub cash: f64,
    #[prost(double, tag = "3")]
    pub balance: f64,
    #[prost(double, optional, tag = "4")]
    pub power: Option<f64>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Market {
    #[prost(int32, tag = "1")]
    pub market: i32,
    #[prost(double, optional, tag = "2")]
    pub assets: Option<f64>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Funds {
    #[prost(double, tag = "1")]
    pub power: f64,
    #[prost(double, tag = "2")]
    pub total_assets: f64,
    #[prost(double, tag = "3")]
    pub cash: f64,
    #[prost(double, tag = "4")]
    pub market_val: f64,
    #[prost(double, tag = "5")]
    pub frozen_cash: f64,
    #[prost(double, optional, tag = "6")]
    pub interest_charged_amount: Option<f64>,
    #[prost(double, optional, tag = "7")]
    pub avl_withdrawal_cash: Option<f64>,
    #[prost(int32, optional, tag = "8")]
    pub currency: Option<i32>,
    #[prost(double, optional, tag = "9")]
    pub available_funds: Option<f64>,
    #[prost(double, optional, tag = "10")]
    pub unrealized_pl: Option<f64>,
    #[prost(double, optional, tag = "11")]
    pub realized_pl: Option<f64>,
    #[prost(int32, optional, tag = "12")]
    pub risk_level: Option<i32>,
    #[prost(double, optional, tag = "13")]
    pub initial_margin: Option<f64>,
    #[prost(double, optional, tag = "14")]
    pub maintenance_margin: Option<f64>,
    #[prost(message, repeated, tag = "15")]
    pub cash_info: Vec<Cash>,
    #[prost(double, optional, tag = "16")]
    pub max_power_short: Option<f64>,
    #[prost(double, optional, tag = "17")]
    pub net_cash_power: Option<f64>,
    #[prost(double, optional, tag = "18")]
    pub long_mv: Option<f64>,
    #[prost(double, optional, tag = "19")]
    pub short_mv: Option<f64>,
    #[prost(double, optional, tag = "20")]
    pub pending_asset: Option<f64>,
    #[prost(double, optional, tag = "21")]
    pub max_withdrawal: Option<f64>,
    #[prost(int32, optional, tag = "22")]
    pub risk_status: Option<i32>,
    #[prost(double, optional, tag = "23")]
    pub margin_call_margin: Option<f64>,
    #[prost(bool, optional, tag = "24")]
    pub is_pdt: Option<bool>,
    #[prost(string, optional, tag = "25")]
    pub pdt_seq: Option<String>,
    #[prost(double, optional, tag = "26")]
    pub beginning_dtbp: Option<f64>,
    #[prost(double, optional, tag = "27")]
    pub remaining_dtbp: Option<f64>,
    #[prost(double, optional, tag = "28")]
    pub dt_call_amount: Option<f64>,
    #[prost(int32, optional, tag = "29")]
    pub dt_status: Option<i32>,
    #[prost(double, optional, tag = "30")]
    pub securities_assets: Option<f64>,
    #[prost(double, optional, tag = "31")]
    pub fund_assets: Option<f64>,
    #[prost(double, optional, tag = "32")]
    pub bond_assets: Option<f64>,
    #[prost(message, repeated, tag = "33")]
    pub market_info: Vec<Market>,
    #[prost(double, optional, tag = "34")]
    pub crypto_mv: Option<f64>,
    #[prost(int32, optional, tag = "35")]
    pub exposure_level: Option<i32>,
    #[prost(double, optional, tag = "36")]
    pub exposure_limit: Option<f64>,
    #[prost(double, optional, tag = "37")]
    pub used_limit: Option<f64>,
    #[prost(double, optional, tag = "38")]
    pub remaining_limit: Option<f64>,
}
