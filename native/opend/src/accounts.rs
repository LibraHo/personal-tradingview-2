//! Trd_GetAccList request, response and US securities context selection.
use prost::Message;

#[derive(Clone, PartialEq, Message)]
struct Query {
    #[prost(uint64, required, tag = "1")]
    user_id: u64,
    #[prost(int32, required, tag = "2")]
    category: i32,
    #[prost(bool, required, tag = "3")]
    general_securities: bool,
}

#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(message, required, tag = "1")]
    query: Query,
}

pub fn request(user_id: u64, category: i32, general_securities: bool) -> Vec<u8> {
    Request {
        query: Query {
            user_id,
            category,
            general_securities,
        },
    }
    .encode_to_vec()
}

#[derive(Clone, PartialEq, Message)]
pub struct Page {
    #[prost(message, repeated, tag = "1")]
    pub accounts: Vec<Account>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Account {
    #[prost(int32, optional, tag = "1")]
    pub environment: Option<i32>,
    #[prost(uint64, tag = "2")]
    pub id: u64,
    #[prost(int32, repeated, tag = "3")]
    pub markets: Vec<i32>,
    #[prost(int32, optional, tag = "4")]
    pub kind: Option<i32>,
    #[prost(string, optional, tag = "5")]
    pub card: Option<String>,
    #[prost(int32, optional, tag = "6")]
    pub firm: Option<i32>,
    #[prost(int32, optional, tag = "7")]
    pub simulation: Option<i32>,
    #[prost(string, optional, tag = "8")]
    pub universal_card: Option<String>,
    #[prost(int32, optional, tag = "9")]
    pub status: Option<i32>,
    #[prost(int32, optional, tag = "10")]
    pub role: Option<i32>,
    #[prost(int32, repeated, tag = "11")]
    pub japan_types: Vec<i32>,
    #[prost(string, optional, tag = "12")]
    pub competition: Option<String>,
}

pub fn market(id: i32) -> &'static str {
    match id {
        1 => "HK",
        2 => "US",
        3 => "CN",
        4 => "HKCC",
        5 => "FUTURES",
        6 => "SG",
        7 => "CRYPTO",
        8 => "AU",
        10 => "FUTURES_SIMULATE_HK",
        11 => "FUTURES_SIMULATE_US",
        12 => "FUTURES_SIMULATE_SG",
        13 => "FUTURES_SIMULATE_JP",
        15 => "JP",
        17 => "PREDICTION",
        111 => "MY",
        112 => "CA",
        113 => "HKFUND",
        123 => "USFUND",
        124 => "SGFUND",
        125 => "MYFUND",
        126 => "JPFUND",
        _ => "N/A",
    }
}

fn name(index: Option<i32>, names: &[&'static str]) -> &'static str {
    index
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| names.get(i))
        .copied()
        .unwrap_or("N/A")
}

impl Account {
    pub fn environment_name(&self) -> &'static str {
        name(self.environment, &["SIMULATE", "REAL"])
    }
    pub fn kind_name(&self) -> &'static str {
        name(
            self.kind,
            &[
                "N/A",
                "CASH",
                "MARGIN",
                "TFSA",
                "RRSP",
                "SRRSP",
                "DERIVATIVES",
            ],
        )
    }
    pub fn firm_name(&self) -> &'static str {
        name(
            self.firm,
            &[
                "N/A",
                "FUTUSECURITIES",
                "FUTUINC",
                "FUTUSG",
                "FUTUAU",
                "FUTUCA",
                "FUTUMY",
                "FUTUJP",
            ],
        )
    }
    pub fn simulation_name(&self) -> &'static str {
        name(
            self.simulation,
            &[
                "N/A",
                "STOCK",
                "OPTION",
                "FUTURES",
                "STOCK_AND_OPTION",
                "COMPETITION",
            ],
        )
    }
    pub fn status_name(&self) -> &'static str {
        name(self.status, &["ACTIVE", "DISABLED"])
    }
    pub fn role_name(&self) -> &'static str {
        name(self.role, &["N/A", "NORMAL", "MASTER", "IPO"])
    }
    pub fn cached_for_us(&self, firm: &str) -> bool {
        self.markets.contains(&2)
            && (self.environment_name() == "SIMULATE"
                || self.firm_name() == "N/A"
                || firm == "N/A"
                || self.firm_name() == firm)
    }
    pub fn visible(&self) -> bool {
        matches!(self.environment, Some(0 | 1)) && self.simulation_name() != "FUTURES"
    }
}

pub fn japan_type(index: i32) -> &'static str {
    name(
        Some(index),
        &[
            "N/A",
            "JP_GENERAL",
            "JP_TOKUTEI",
            "JP_NISA_GENERAL",
            "JP_NISA_TSUMITATE",
            "JP_GENERAL_SHORT",
            "JP_TOKUTEI_SHORT",
            "JP_HONPO_GENERAL",
            "JP_GAIKOKU_GENERAL",
            "JP_HONPO_TOKUTEI",
            "JP_GAIKOKU_TOKUTEI",
            "JP_DERIVATIVE_LONG",
            "JP_DERIVATIVE_SHORT",
            "JP_HONPO_DERIVATIVE_GENERAL",
            "JP_GAIKOKU_DERIVATIVE_GENERAL",
            "JP_HONPO_DERIVATIVE_TOKUTEI",
            "JP_GAIKOKU_DERIVATIVE_TOKUTEI",
        ],
    )
}
