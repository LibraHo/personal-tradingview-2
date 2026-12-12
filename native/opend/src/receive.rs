//! Complete inbound packet boundaries. Preserve the SDK's handling of a header-only receive.
use sha1::{Digest, Sha1};

pub const HANDLERS: &[(u32, &str)] = &[
    (1003, "SysNotifyHandlerBase"),
    (1004, "KeepAliveHandlerBase"),
    (2208, "TradeOrderHandlerBase"),
    (2218, "TradeDealHandlerBase"),
    (3005, "StockQuoteHandlerBase"),
    (3007, "CurKlineHandlerBase"),
    (3009, "RTDataHandlerBase"),
    (3011, "TickerHandlerBase"),
    (3013, "OrderBookHandlerBase"),
    (3015, "BrokerHandlerBase"),
    (3019, "PriceReminderHandlerBase"),
    (3310, "OptionEventHandlerBase"),
    (3261, "IndicatorCalcHandlerBase"),
    (3450, "EventContractOrderBookHandlerBase"),
    (3451, "EventContractKlineHandlerBase"),
    (3452, "EventContractTickerHandlerBase"),
];

/// Heartbeats have a registered decoder but are replies to client requests.
pub fn is_push(protocol: u32) -> bool {
    protocol != 1004 && HANDLERS.iter().any(|&(code, _)| code == protocol)
}

pub const HEADER: usize = 44;
pub struct Frame {
    pub protocol: u32,
    pub format: u8,
    pub serial: u32,
    pub end: usize,
    digest: [u8; 20],
}

impl Frame {
    pub fn read(header: &[u8], available: usize) -> Option<Self> {
        if available <= HEADER || header.len() != HEADER {
            return None;
        }
        let u32_at =
            |start: usize| u32::from_le_bytes(header[start..start + 4].try_into().unwrap());
        let end = HEADER.checked_add(u32_at(12) as usize)?;
        if end > available {
            return None;
        }
        Some(Self {
            protocol: u32_at(2),
            format: header[6],
            serial: u32_at(8),
            end,
            digest: header[16..36].try_into().unwrap(),
        })
    }
    pub fn matches(&self, plain: &[u8]) -> bool {
        Sha1::digest(plain).as_slice() == self.digest
    }
}
