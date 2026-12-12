//! Transport encryption negotiated by OpenD. The modern CBC mode restarts with the
//! session IV for each packet. Older ECB sessions append a separate plaintext length block.
use openssl::symm::{Cipher, Crypter, Mode};

pub fn encrypt(plain: &[u8], key: &[u8], iv: Option<&[u8]>) -> Option<Vec<u8>> {
    if iv.is_some_and(|v| v.len() != 16) {
        return None;
    }
    let cipher = match (key.len(), iv.is_some()) {
        (16, false) => Cipher::aes_128_ecb(),
        (24, false) => Cipher::aes_192_ecb(),
        (32, false) => Cipher::aes_256_ecb(),
        (16, true) => Cipher::aes_128_cbc(),
        (24, true) => Cipher::aes_192_cbc(),
        (32, true) => Cipher::aes_256_cbc(),
        _ => return None,
    };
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
