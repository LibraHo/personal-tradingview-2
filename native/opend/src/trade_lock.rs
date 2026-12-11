//! The OpenD trade-lock protocol uses the MD5 of the UTF-8 password for unlocking.
use md5::{Digest, Md5};
use prost::Message;
#[derive(Clone, PartialEq, Message)]
struct Query {
    #[prost(bool, required, tag = "1")]
    unlock: bool,
    #[prost(string, required, tag = "2")]
    digest: String,
    #[prost(int32, required, tag = "3")]
    firm: i32,
}
#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(message, required, tag = "1")]
    query: Query,
}
pub fn request(unlock: bool, password: &str, firm: i32) -> Vec<u8> {
    let digest = if unlock {
        format!("{:x}", Md5::digest(password.as_bytes()))
    } else {
        String::new()
    };
    Request {
        query: Query {
            unlock,
            digest,
            firm,
        },
    }
    .encode_to_vec()
}
#[derive(Clone, PartialEq, Message)]
struct Reply {
    #[prost(int32, optional, tag = "1", default = "-400")]
    status: Option<i32>,
}
pub fn accepted(data: &[u8]) -> Result<bool, prost::DecodeError> {
    Ok(Reply::decode(data)?.status() == 0)
}
