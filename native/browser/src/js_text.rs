//! ECMAScript whitespace and case conversion on UTF-16 code units.
pub(super) fn js_space(unit: u16) -> bool {
    char::from_u32(unit as u32)
        .is_some_and(|c| c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace()))
}

pub(super) fn trimmed(input: &[u16]) -> &[u16] {
    let start = input.iter().take_while(|c| js_space(**c)).count();
    let remaining = &input[start..];
    let end = remaining.iter().rev().take_while(|c| js_space(**c)).count();
    &remaining[..remaining.len() - end]
}

// JavaScript compares UTF-16 names after lowercasing. A 24-unit cut may leave a lone surrogate.
pub(super) fn case_units(input: &[u16], upper: bool) -> Vec<u16> {
    let convert = |s: &str| {
        if upper {
            s.to_uppercase()
        } else {
            s.to_lowercase()
        }
    };
    let mut key = Vec::new();
    let mut run = String::new();
    for decoded in char::decode_utf16(input.iter().copied()) {
        match decoded {
            Ok(c) => run.push(c),
            Err(error) => {
                key.extend(convert(&run).encode_utf16());
                run.clear();
                key.push(error.unpaired_surrogate());
            }
        }
    }
    key.extend(convert(&run).encode_utf16());
    key
}
