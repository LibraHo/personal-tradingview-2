//! Transport encryption negotiated by OpenD. The modern CBC mode restarts with the
//! session IV for each packet. Older ECB sessions append a separate plaintext length block.
use openssl::symm::{Cipher, Crypter, Mode};

fn session_cipher(key: &[u8], iv: Option<&[u8]>) -> Option<Cipher> {
    if iv.is_some_and(|v| v.len() != 16) {
        return None;
    }
    Some(match (key.len(), iv.is_some()) {
        (16, false) => Cipher::aes_128_ecb(),
        (24, false) => Cipher::aes_192_ecb(),
        (32, false) => Cipher::aes_256_ecb(),
        (16, true) => Cipher::aes_128_cbc(),
        (24, true) => Cipher::aes_192_cbc(),
        (32, true) => Cipher::aes_256_cbc(),
        _ => return None,
    })
}

pub fn encrypt(plain: &[u8], key: &[u8], iv: Option<&[u8]>) -> Option<Vec<u8>> {
    let cipher = session_cipher(key, iv)?;
    let mut ctx = Crypter::new(cipher, Mode::Encrypt, key, iv).ok()?;
    let tail = plain.len() % 16;
    let mut input = std::borrow::Cow::Borrowed(plain);
    if iv.is_none() {
        ctx.pad(false);
        if tail != 0 {
            input
                .to_mut()
                .resize(plain.len().checked_add(16 - tail)?, 0);
        }
    }
    let mut encrypted = vec![0; input.len().checked_add(16)?];
    let used = ctx.update(&input, &mut encrypted).ok()?;
    let final_size = ctx.finalize(&mut encrypted[used..]).ok()?;
    encrypted.truncate(used + final_size);
    if iv.is_none() {
        let mut trailer = [0; 16];
        trailer[15] = tail as u8;
        encrypted.extend_from_slice(&trailer);
    }
    Some(encrypted)
}

/// Decode negotiated AES packets. Nonstandard padding and lengths are sent to the
/// SDK compatibility handler so its original error response is retained.
pub fn decrypt(wire: &[u8], key: &[u8], iv: Option<&[u8]>) -> Option<Vec<u8>> {
    let cipher = session_cipher(key, iv)?;
    let mut data = wire;
    let mut tail = 0usize;
    let mut ctx = Crypter::new(cipher, Mode::Decrypt, key, iv).ok()?;
    if iv.is_none() {
        let (body, trailer) = wire.split_at(wire.len().checked_sub(16)?);
        tail = usize::from(trailer[15]);
        if trailer[..15].iter().any(|&v| v != 0) || tail >= 16 {
            return None;
        }
        data = body;
        ctx.pad(false);
    }
    let mut plain = vec![0; data.len().checked_add(16)?];
    let count = ctx.update(data, &mut plain).ok()?;
    let end = count + ctx.finalize(&mut plain[count..]).ok()?;
    let padding = if tail > 0 { 16 - tail } else { 0 };
    plain.truncate(end.checked_sub(padding)?);
    Some(plain)
}
