use sha1::{Digest, Sha1};

pub fn request_id(kind: &str, key: &str) -> String {
    // RFC 9562 URL namespace. These ids must continue to address receipts created by V1.
    let namespace = [
        0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30,
        0xc8,
    ];
    let mut hash = Sha1::new();
    hash.update(namespace);
    hash.update("nas-market/");
    hash.update(kind);
    hash.update("/");
    hash.update(key);
    let mut bytes = hash.finalize();
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    bytes[..16].iter().map(|b| format!("{b:02x}")).collect()
}
