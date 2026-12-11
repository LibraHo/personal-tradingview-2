//! Qot_RequestHistoryKL (3103), projected onto the OHLCV fields used by NAS Market.
use super::snapshot::{Header, Security};
use prost::Message;

#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(message, required, tag = "1")]
    query: Query,
}
#[derive(Clone, PartialEq, Message)]
pub struct Query {
    #[prost(int32, required, tag = "1")]
    pub adjustment: i32,
    #[prost(int32, required, tag = "2")]
    pub period: i32,
    #[prost(message, required, tag = "3")]
    pub security: Security,
    #[prost(string, required, tag = "4")]
    pub from: String,
    #[prost(string, required, tag = "5")]
    pub until: String,
    #[prost(int32, optional, tag = "6")]
    pub count: Option<i32>,
    #[prost(int64, optional, tag = "7")]
    pub fields: Option<i64>,
    #[prost(bytes = "vec", optional, tag = "8")]
    pub next: Option<Vec<u8>>,
    #[prost(bool, optional, tag = "9")]
    pub extended: Option<bool>,
    #[prost(int32, optional, tag = "10")]
    pub session: Option<i32>,
    #[prost(message, optional, tag = "100")]
    pub(crate) header: Option<Header>,
}
pub fn request(query: Query) -> Vec<u8> {
    Request { query }.encode_to_vec()
}

impl Query {
    pub fn new(
        security: Security,
        adjustment: i32,
        period: i32,
        from: String,
        until: String,
        count: i32,
        fields: i64,
        next: Option<Vec<u8>>,
        extended: bool,
        session: i32,
        firm: Option<i32>,
    ) -> Self {
        Self {
            security,
            adjustment,
            period,
            from,
            until,
            count: Some(count),
            fields: Some(fields),
            next,
            extended: extended.then_some(true),
            session: Some(session),
            header: firm.map(|value| Header { firm: Some(value) }),
        }
    }
}
#[derive(Clone, PartialEq, Message)]
struct WireBar {
    #[prost(string, tag = "1")]
    time: String,
    #[prost(bool, tag = "2")]
    blank: bool,
    #[prost(double, optional, tag = "3")]
    high: Option<f64>,
    #[prost(double, optional, tag = "4")]
    open: Option<f64>,
    #[prost(double, optional, tag = "5")]
    low: Option<f64>,
    #[prost(double, optional, tag = "6")]
    close: Option<f64>,
    #[prost(int64, optional, tag = "8")]
    volume: Option<i64>,
    #[prost(double, optional, tag = "9")]
    turnover: Option<f64>,
    #[prost(double, optional, tag = "14")]
    fractional_volume: Option<f64>,
}
#[derive(Clone, PartialEq, Message)]
struct Results {
    #[prost(message, repeated, tag = "2")]
    bars: Vec<WireBar>,
    #[prost(bytes = "vec", optional, tag = "3")]
    next: Option<Vec<u8>>,
}
#[derive(Clone, PartialEq, Message)]
struct Response {
    #[prost(int32, optional, tag = "1", default = "-400")]
    status: Option<i32>,
    #[prost(string, tag = "2")]
    detail: String,
    #[prost(message, optional, tag = "4")]
    results: Option<Results>,
}

pub struct Bar {
    pub time: String,
    pub prices: [f64; 4],
    pub volume: Option<f64>,
    pub turnover: Option<f64>,
}
pub struct Page {
    pub rows: Vec<Bar>,
    pub next: Option<Vec<u8>>,
}

pub fn decode(body: &[u8]) -> Result<Result<Page, String>, prost::DecodeError> {
    let response = Response::decode(body)?;
    if response.status() != 0 {
        return Ok(Err(response.detail));
    }
    let results = response.results.unwrap_or_default();
    let mut prices = [f64::NAN; 4];
    let (mut volume, mut turnover) = (None, None);
    let mut rows = Vec::with_capacity(results.bars.len());
    // The pinned SDK retains the preceding nonblank row's optional fields within
    // this response only. Empty K-lines do not change those fields.
    for bar in results.bars.into_iter().filter(|b| !b.blank) {
        for (slot, value) in prices
            .iter_mut()
            .zip([bar.open, bar.high, bar.low, bar.close])
        {
            if let Some(v) = value {
                *slot = v;
            }
        }
        volume = bar
            .fractional_volume
            .or_else(|| bar.volume.map(|v| v as f64))
            .or(volume);
        turnover = bar.turnover.or(turnover);
        rows.push(Bar {
            time: bar.time,
            prices,
            volume,
            turnover,
        });
    }
    Ok(Ok(Page {
        rows,
        next: results.next,
    }))
}
