//! Complete inbound packet boundaries. Preserve the SDK's handling of a header-only receive.
use sha1::{Digest, Sha1};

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
