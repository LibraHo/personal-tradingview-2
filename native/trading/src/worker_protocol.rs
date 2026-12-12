//! Private protocol shared by the HTTP listener and local market and broker adapters.
pub const MAX_REQUEST: usize = 1 << 20;

pub fn request_size(bytes: [u8; 4]) -> Option<usize> {
    let size = u32::from_be_bytes(bytes) as usize;
    (size <= MAX_REQUEST).then_some(size)
}

pub fn subscription(bytes: &[u8]) -> Option<[String; 3]> {
    serde_json::from_slice(bytes).ok()
}

// CPython's compact JSON encoder uses shortest round-trip digits and switches
// to signed scientific notation below 1e-4 and at 1e16.
pub fn float(value: f64) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    let mut buffer = ryu::Buffer::new();
    let shortest = buffer.format_finite(value);
    if let Some((mantissa, exponent)) = shortest.split_once('e') {
        let exp = exponent.parse::<i32>().ok()?;
        return Some(format!("{mantissa}e{exp:+03}"));
    }
    // Ryu also uses fixed notation for the -5 decade. Reuse its digits.
    if let Some(digits) = shortest.trim_start_matches('-').strip_prefix("0.0000") {
        let (first, tail) = digits.split_at(1);
        let sign = if value.is_sign_negative() { "-" } else { "" };
        let dot = if tail.is_empty() { "" } else { "." };
        return Some(format!("{sign}{first}{dot}{tail}e-05"));
    }
    Some(shortest.to_owned())
}
