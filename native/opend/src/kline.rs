//! Shared wire fields of Qot_Common.KLine.
use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct WireBar {
    #[prost(string, tag = "1")]
    pub time: String,
    #[prost(bool, tag = "2")]
    pub blank: bool,
    #[prost(double, optional, tag = "3")]
    pub high: Option<f64>,
    #[prost(double, optional, tag = "4")]
    pub open: Option<f64>,
    #[prost(double, optional, tag = "5")]
    pub low: Option<f64>,
    #[prost(double, optional, tag = "6")]
    pub close: Option<f64>,
    #[prost(double, tag = "7")]
    pub last_close: f64,
    #[prost(int64, optional, tag = "8")]
    pub volume: Option<i64>,
    #[prost(double, optional, tag = "9")]
    pub turnover: Option<f64>,
    #[prost(double, tag = "10")]
    pub turnover_rate: f64,
    #[prost(double, tag = "11")]
    pub pe: f64,
    #[prost(double, optional, tag = "14")]
    pub fractional_volume: Option<f64>,
}
