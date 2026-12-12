//! Selected fields of Qot_GetSecuritySnapshot (3203) for watchlists and option volumes.
//! Trading snapshots have a separate projection.
use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct Security {
    #[prost(int32, required, tag = "1")]
    pub market: i32,
    #[prost(string, required, tag = "2")]
    pub code: String,
}
#[derive(Clone, PartialEq, Message)]
pub(crate) struct Header {
    #[prost(int32, optional, tag = "1")]
    pub(crate) firm: Option<i32>,
}
#[derive(Clone, PartialEq, Message)]
struct Query {
    #[prost(message, repeated, tag = "1")]
    stocks: Vec<Security>,
    #[prost(message, optional, tag = "100")]
    header: Option<Header>,
}
#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(message, required, tag = "1")]
    query: Query,
}
pub fn request(
    symbols: Vec<String>,
    markets: &std::collections::HashMap<String, i32>,
    firm: Option<i32>,
) -> Result<Vec<u8>, String> {
    let mut stocks = Vec::with_capacity(symbols.len());
    let mut errors = Vec::new();
    for symbol in symbols {
        let parsed = symbol.split_once('.').and_then(|(prefix, code)| {
            markets
                .get(prefix)
                .filter(|_| !code.is_empty())
                .map(|&market| Security {
                    market,
                    code: code.to_owned(),
                })
        });
        match parsed {
            Some(stock) => stocks.push(stock),
            None => errors.push(format!(
                "ERROR. format of code {symbol} is wrong. (US.AAPL, HK.00700, SZ.000001)"
            )),
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    let header = firm.map(|id| Header { firm: Some(id) });
    Ok(Request {
        query: Query { stocks, header },
    }
    .encode_to_vec())
}

#[derive(Clone, PartialEq, Message)]
pub struct SessionQuote {
    #[prost(double, optional, tag = "1")]
    pub price: Option<f64>,
    #[prost(double, optional, tag = "7")]
    pub change: Option<f64>,
}
#[derive(Clone, PartialEq, Message)]
pub struct Quote {
    #[prost(message, optional, tag = "1")]
    pub security: Option<Security>,
    #[prost(string, tag = "7")]
    pub time: String,
    #[prost(double, tag = "11")]
    pub previous: f64,
    #[prost(double, tag = "12")]
    pub last: f64,
    #[prost(int64, tag = "13")]
    pub volume: i64,
    #[prost(double, optional, tag = "43")]
    pub hp_volume: Option<f64>,
    #[prost(message, optional, tag = "37")]
    pub pre: Option<SessionQuote>,
    #[prost(message, optional, tag = "38")]
    pub after: Option<SessionQuote>,
    #[prost(string, optional, tag = "41")]
    pub name: Option<String>,
    #[prost(message, optional, tag = "42")]
    pub overnight: Option<SessionQuote>,
}
#[derive(Clone, PartialEq, Message)]
struct Item {
    #[prost(message, optional, tag = "1")]
    basic: Option<Quote>,
}
#[derive(Clone, PartialEq, Message)]
struct Results {
    #[prost(message, repeated, tag = "1")]
    items: Vec<Item>,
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
pub fn decode(data: &[u8]) -> Result<Result<Vec<Quote>, String>, prost::DecodeError> {
    let response = Response::decode(data)?;
    if response.status() != 0 {
        return Ok(Err(response.detail.unwrap_or_default()));
    }
    Ok(Ok(response
        .results
        .unwrap_or_default()
        .items
        .into_iter()
        .map(|r| r.basic.unwrap_or_default())
        .collect()))
}
