//! Trd_ModifyOrder and Trd_PlaceOrder use the same serial in the envelope and packet ID.
use crate::positions::Header;
use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct Packet {
    #[prost(uint64, required, tag = "1")]
    pub connection: u64,
    #[prost(uint32, required, tag = "2")]
    pub serial: u32,
}
#[derive(Clone, PartialEq, Message)]
pub struct Modify {
    #[prost(message, required, tag = "1")]
    pub packet: Packet,
    #[prost(message, required, tag = "2")]
    pub header: Header,
    #[prost(uint64, required, tag = "3")]
    pub legacy_id: u64,
    #[prost(int32, required, tag = "4")]
    pub operation: i32,
    #[prost(bool, required, tag = "5")]
    pub all: bool,
    #[prost(double, optional, tag = "8")]
    pub quantity: Option<f64>,
    #[prost(double, optional, tag = "9")]
    pub price: Option<f64>,
    #[prost(bool, optional, tag = "10")]
    pub adjust: Option<bool>,
    #[prost(double, optional, tag = "11")]
    pub adjustment: Option<f64>,
    #[prost(double, optional, tag = "12")]
    pub aux: Option<f64>,
    #[prost(int32, optional, tag = "13")]
    pub trail_type: Option<i32>,
    #[prost(double, optional, tag = "14")]
    pub trail_value: Option<f64>,
    #[prost(double, optional, tag = "15")]
    pub trail_spread: Option<f64>,
    #[prost(string, required, tag = "16")]
    pub id: String,
}
#[derive(Clone, PartialEq, Message)]
pub struct Request<Q: Message + Default + std::fmt::Debug> {
    #[prost(message, required, tag = "1")]
    pub query: Q,
}
#[derive(Clone, PartialEq, Message)]
pub struct Acknowledgement {
    #[prost(message, optional, tag = "1")]
    pub header: Option<Environment>,
    #[prost(string, tag = "3")]
    pub id: String,
}
#[derive(Clone, PartialEq, Message)]
pub struct Environment {
    #[prost(int32, optional, tag = "1")]
    pub value: Option<i32>,
}

impl<Q: Message + Default + std::fmt::Debug> Request<Q> {
    pub fn bytes(self) -> Vec<u8> {
        self.encode_to_vec()
    }
}

#[derive(Clone, PartialEq, Message)]
pub struct Place {
    #[prost(message, required, tag = "1")]
    pub packet: Packet,
    #[prost(message, required, tag = "2")]
    pub header: Header,
    #[prost(int32, required, tag = "3")]
    pub side: i32,
    #[prost(int32, required, tag = "4")]
    pub kind: i32,
    #[prost(string, required, tag = "5")]
    pub code: String,
    #[prost(double, required, tag = "6")]
    pub quantity: f64,
    #[prost(double, required, tag = "7")]
    pub price: f64,
    #[prost(bool, required, tag = "8")]
    pub adjust: bool,
    #[prost(double, required, tag = "9")]
    pub adjustment: f64,
    #[prost(int32, required, tag = "10")]
    pub security_market: i32,
    #[prost(string, optional, tag = "11")]
    pub remark: Option<String>,
    #[prost(int32, required, tag = "12")]
    pub tif: i32,
    #[prost(bool, required, tag = "13")]
    pub outside_hours: bool,
    #[prost(double, optional, tag = "14")]
    pub aux: Option<f64>,
    #[prost(int32, optional, tag = "15")]
    pub trail_type: Option<i32>,
    #[prost(double, optional, tag = "16")]
    pub trail_value: Option<f64>,
    #[prost(double, optional, tag = "17")]
    pub trail_spread: Option<f64>,
    #[prost(int32, required, tag = "18")]
    pub session: i32,
}
