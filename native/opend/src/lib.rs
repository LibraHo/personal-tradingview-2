//! Quote, account and trading protocol messages used with the independent OpenD service.
pub mod accounts;
pub mod capacity;
pub mod commands;
pub mod fills;
pub mod funds;
pub mod history;
pub mod kline;
pub mod options;
pub mod order_flow;
pub mod orders;
pub mod positions;
pub mod push;
pub mod receive;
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
    packet_frame(protocol, serial, 0, plain, transmitted, transmitted.len())
}

/// Serialise the OpenD fixed header. The checksum always covers the plaintext.
/// The SDK passes a character count for unencrypted JSON packets.
pub fn packet_frame(
    protocol: u32,
    serial: u32,
    format: u8,
    plain: &[u8],
    transmitted: &[u8],
    size: usize,
) -> Option<Vec<u8>> {
    let length = u32::try_from(size).ok()?;
    let mut frame = Vec::with_capacity(44usize.checked_add(size)?);
    frame.extend_from_slice(b"FT");
    frame.extend_from_slice(&protocol.to_le_bytes());
    frame.extend_from_slice(&[format, 0]);
    frame.extend_from_slice(&serial.to_le_bytes());
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(&Sha1::digest(plain));
    frame.extend_from_slice(&[0; 8]);
    frame.extend_from_slice(&transmitted[..size.min(transmitted.len())]);
    frame.resize(44 + size, 0);
    Some(frame)
}

pub mod trade_lock;
pub mod trading_quote;

#[cfg(feature = "encryption")]
pub mod packet_cipher;
pub mod handshake;

#[cfg(feature = "sockets")]
pub mod socket;
