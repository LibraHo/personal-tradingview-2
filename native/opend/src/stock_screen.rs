//! Qot_StockScreen (3252), proto2. Only the fields needed by the chip panel are read.
use prost::Message;

pub const CODE: i32 = 1101;
pub const MARKET_CAP: i32 = 2301;
pub const PROFIT: i32 = 5101;
pub const OVERLAP: i32 = 5102;

#[derive(Clone, PartialEq, Message)]
struct Property {
    #[prost(int32, optional, tag = "1")]
    name: Option<i32>,
}
fn property(name: i32) -> Option<Property> {
    Some(Property { name: Some(name) })
}

#[derive(Clone, PartialEq, Message)]
struct SimpleField {
    #[prost(int32, optional, tag = "1")]
    field: Option<i32>,
    #[prost(int64, repeated, packed = "false", tag = "2")]
    values: Vec<i64>,
}
#[derive(Clone, PartialEq, Message)]
struct Filter {
    #[prost(message, optional, tag = "1")]
    simple: Option<SimpleField>,
}
#[derive(Clone, PartialEq, Message)]
struct Retrieve {
    #[prost(message, optional, tag = "1")]
    basic: Option<Property>,
    #[prost(message, optional, tag = "6")]
    featured: Option<Property>,
}
#[derive(Clone, PartialEq, Message)]
struct Sort {
    #[prost(int32, required, tag = "1")]
    direction: i32,
    #[prost(message, optional, tag = "3")]
    simple: Option<Property>,
}
#[derive(Clone, PartialEq, Message)]
struct Query {
    #[prost(message, repeated, tag = "1")]
    filter: Vec<Filter>,
    #[prost(message, repeated, tag = "2")]
    retrieve: Vec<Retrieve>,
    #[prost(message, optional, tag = "4")]
    sort: Option<Sort>,
    #[prost(int32, optional, tag = "5")]
    offset: Option<i32>,
    #[prost(int32, optional, tag = "6")]
    count: Option<i32>,
}
#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(message, required, tag = "1")]
    query: Query,
}

pub fn request(market: &str, offset: i32, count: i32) -> Option<Vec<u8>> {
    let market = match market {
        "US" => 2,
        "CN" => 3,
        _ => return None,
    };
    let mut retrieve = vec![Retrieve {
        basic: property(CODE),
        featured: None,
    }];
    retrieve.extend([PROFIT, OVERLAP].map(|name| Retrieve {
        basic: None,
        featured: property(name),
    }));
    let query = Query {
        filter: vec![Filter {
            simple: Some(SimpleField {
                field: Some(1),
                values: vec![market],
            }),
        }],
        retrieve,
        sort: Some(Sort {
            direction: 2,
            simple: property(MARKET_CAP),
        }),
        offset: Some(offset),
        count: Some(count),
    };
    Some(Request { query }.encode_to_vec())
}

#[derive(Clone, PartialEq, Message)]
struct Value {
    #[prost(message, optional, tag = "1")]
    property: Option<Property>,
    #[prost(int32, optional, tag = "2")]
    kind: Option<i32>,
    #[prost(string, optional, tag = "3")]
    text: Option<String>,
    #[prost(double, optional, tag = "6")]
    decimal: Option<f64>,
}
#[derive(Clone, PartialEq, Message)]
struct Field {
    #[prost(message, optional, tag = "1")]
    basic: Option<Value>,
    #[prost(message, optional, tag = "6")]
    featured: Option<Value>,
}
#[derive(Clone, PartialEq, Message)]
struct Item {
    #[prost(message, repeated, tag = "2")]
    fields: Vec<Field>,
}
#[derive(Clone, PartialEq, Message)]
struct Results {
    #[prost(message, repeated, tag = "2")]
    stocks: Vec<Item>,
    #[prost(int32, optional, tag = "4")]
    total: Option<i32>,
}
#[derive(Clone, PartialEq, Message)]
struct Response {
    #[prost(int32, optional, tag = "1", default = "-400")]
    status: Option<i32>,
    #[prost(string, optional, tag = "2")]
    detail: Option<String>,
    #[prost(message, optional, tag = "4")]
    results: Option<Results>,
}

pub fn stock_symbol(market: &str, code: &str) -> Option<String> {
    let bytes = code.as_bytes();
    let prefix = match market {
        "US" if (1..=12).contains(&bytes.len())
            && bytes[0].is_ascii_uppercase()
            && bytes
                .iter()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'.') =>
        {
            "US"
        }
        "CN" if bytes.len() == 6 && bytes.iter().all(u8::is_ascii_digit) => {
            if code.starts_with('6') || code.starts_with("900") {
                "SH"
            } else if code.starts_with(['0', '3']) || code.starts_with("200") {
                "SZ"
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some(format!("{prefix}.{code}"))
}

pub struct Stock {
    pub symbol: String,
    pub profit: Option<f64>,
    pub overlap: Option<f64>,
}
pub struct Page {
    pub total: i32,
    pub stocks: Vec<Stock>,
}

fn chip_values(item: Item, market: &str) -> Option<Stock> {
    let mut code = String::new();
    let (mut profit, mut overlap) = (None, None);
    for field in item.fields {
        if let Some(value) = field.basic {
            if value.property.and_then(|v| v.name) == Some(CODE) && value.kind == Some(1) {
                if let Some(text) = value.text {
                    code = text
                }
            }
        } else if let Some(value) = field.featured {
            if value.kind != Some(4) {
                continue;
            }
            let Some(ratio) = value.decimal.filter(|v| (0.0..=1.0).contains(v)) else {
                continue;
            };
            match value.property.and_then(|v| v.name) {
                Some(PROFIT) => profit = Some(ratio),
                Some(OVERLAP) => overlap = Some(ratio),
                _ => {}
            }
        }
    }
    Some(Stock {
        symbol: stock_symbol(market, &code)?,
        profit,
        overlap,
    })
}

pub fn response(bytes: &[u8], market: &str) -> Result<Result<Page, String>, prost::DecodeError> {
    let reply = Response::decode(bytes)?;
    if reply.status() != 0 {
        return Ok(Err(reply.detail.unwrap_or_default()));
    }
    let results = reply.results.unwrap_or_default();
    let Some(total) = results.total.filter(|t| *t >= 0) else {
        return Ok(Err("OpenD 筹码分页缺少证券总数".to_owned()));
    };
    let stocks = results
        .stocks
        .into_iter()
        .filter_map(|s| chip_values(s, market))
        .collect();
    Ok(Ok(Page { total, stocks }))
}
