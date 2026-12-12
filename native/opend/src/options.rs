//! Static US equity option chains and expiration dates on an established quote connection.
use crate::snapshot::{Header, Security};
use prost::Message;
#[derive(Clone, PartialEq, Message)]
struct DatesQuery {
    #[prost(message, required, tag = "1")]
    owner: Security,
    #[prost(int32, required, tag = "2")]
    index_kind: i32,
    #[prost(message, optional, tag = "100")]
    header: Option<Header>,
}
#[derive(Clone, PartialEq, Message)]
struct DatesRequest {
    #[prost(message, required, tag = "1")]
    query: DatesQuery,
}
#[derive(Clone, PartialEq, Message)]
struct ChainQuery {
    #[prost(message, required, tag = "1")]
    owner: Security,
    #[prost(int32, required, tag = "2")]
    side: i32,
    #[prost(int32, required, tag = "3")]
    condition: i32,
    #[prost(string, required, tag = "4")]
    start: String,
    #[prost(string, required, tag = "5")]
    end: String,
    #[prost(int32, required, tag = "6")]
    index_kind: i32,
    #[prost(message, optional, tag = "100")]
    header: Option<Header>,
}
#[derive(Clone, PartialEq, Message)]
struct ChainRequest {
    #[prost(message, required, tag = "1")]
    query: ChainQuery,
}
pub fn request(owner: Security, date: Option<String>, firm: Option<i32>) -> Vec<u8> {
    let header = firm.map(|firm| Header { firm: Some(firm) });
    match date {
        Some(date) => ChainRequest {
            query: ChainQuery {
                owner,
                side: 0,
                condition: 0,
                start: date.clone(),
                end: date,
                index_kind: 1,
                header,
            },
        }
        .encode_to_vec(),
        None => DatesRequest {
            query: DatesQuery {
                owner,
                index_kind: 1,
                header,
            },
        }
        .encode_to_vec(),
    }
}
#[derive(Clone, PartialEq, Message)]
pub struct Dates {
    #[prost(message, repeated, tag = "1")]
    entries: Vec<Expiry>,
}
#[derive(Clone, PartialEq, Message)]
struct Expiry {
    #[prost(string, optional, tag = "1")]
    day: Option<String>,
}
impl Dates {
    pub fn sorted(self) -> Vec<String> {
        let mut days: Vec<_> = self
            .entries
            .into_iter()
            .map(|v| v.day.unwrap_or_else(|| " ".into()))
            .collect();
        days.sort();
        days.dedup();
        days
    }
}
#[derive(Clone, PartialEq, Message)]
pub struct Chain {
    #[prost(message, repeated, tag = "1")]
    entries: Vec<Series>,
}
#[derive(Clone, PartialEq, Message)]
struct Series {
    #[prost(message, repeated, tag = "2")]
    pairs: Vec<Pair>,
}
#[derive(Clone, PartialEq, Message)]
struct Pair {
    #[prost(message, optional, tag = "1")]
    call: Option<Contract>,
    #[prost(message, optional, tag = "2")]
    put: Option<Contract>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Contract {
    #[prost(message, required, tag = "1")]
    pub basic: Basic,
    #[prost(message, optional, tag = "3")]
    pub terms: Option<Terms>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Basic {
    #[prost(message, required, tag = "1")]
    pub security: Security,
    #[prost(int64, required, tag = "2")]
    pub id: i64,
    #[prost(int32, required, tag = "3")]
    pub lot: i32,
    #[prost(int32, optional, tag = "4")]
    pub kind: Option<i32>,
    #[prost(string, required, tag = "5")]
    pub name: String,
    #[prost(bool, optional, tag = "7")]
    pub delisting: Option<bool>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Terms {
    #[prost(int32, required, tag = "1")]
    pub side: i32,
    #[prost(message, required, tag = "2")]
    pub owner: Security,
    #[prost(string, required, tag = "3")]
    pub day: String,
    #[prost(double, required, tag = "4")]
    pub strike: f64,
    #[prost(bool, required, tag = "5")]
    pub suspended: bool,
    #[prost(int32, required, tag = "8")]
    pub index_kind: i32,
    #[prost(int32, optional, tag = "9")]
    pub cycle: Option<i32>,
    #[prost(int32, optional, tag = "10")]
    pub standard: Option<i32>,
    #[prost(int32, optional, tag = "11")]
    pub settlement: Option<i32>,
}
impl Contract {
    fn day(&self) -> &str {
        self.terms.as_ref().map_or("", |v| v.day.as_str())
    }
    fn strike(&self) -> (u8, f64) {
        match self.terms.as_ref() {
            Some(terms) if terms.strike.is_nan() => (2, 0.),
            None => (1, 0.), // SDK's "N/A" sorts after numeric values but before missing numeric values.
            Some(terms) => (0, terms.strike),
        }
    }
}
impl Chain {
    pub fn sorted(self) -> Vec<Contract> {
        let mut rows: Vec<_> = self
            .entries
            .into_iter()
            .flat_map(|s| s.pairs)
            .flat_map(|p| p.call.into_iter().chain(p.put))
            .collect();
        rows.sort_by(|a, b| {
            a.day()
                .cmp(b.day())
                .then_with(|| a.strike().partial_cmp(&b.strike()).unwrap())
        });
        rows
    }
}
