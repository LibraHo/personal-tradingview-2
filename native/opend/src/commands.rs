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
