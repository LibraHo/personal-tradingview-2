//! Read-only OpenD protocol messages used by NAS Market.
pub mod accounts;
pub mod capacity;
pub mod commands;
pub mod fills;
pub mod funds;
pub mod history;
pub mod kline;
pub mod order_flow;
pub mod orders;
pub mod options;
pub mod positions;
pub mod push;
pub mod snapshot;
pub mod stock_screen;

use sha1::{Digest, Sha1};

/// OpenD protocol version zero, Protobuf, for read-only quote requests.
/// The connection adapter supplies the encrypted body when encryption is enabled.
pub fn quote_frame(
    protocol: u32,
    serial: u32,
    plain: &[u8],
    transmitted: &[u8],
) -> Option<Vec<u8>> {
    let length = u32::try_from(transmitted.len()).ok()?;
    let mut frame = Vec::with_capacity(44 + transmitted.len());
    frame.extend_from_slice(b"FT");
    frame.extend_from_slice(&protocol.to_le_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&serial.to_le_bytes());
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(&Sha1::digest(plain));
    frame.extend_from_slice(&[0; 8]);
    frame.extend_from_slice(transmitted);
    Some(frame)
}

pub mod trade_lock;
pub mod trading_quote;
