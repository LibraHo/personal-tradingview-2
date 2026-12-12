//! Shared bracket syntax. Each consumer applies its own label limits and whitespace rules.
pub fn symbol(code: &str, market: &str) -> bool {
    let Some((exchange, id)) = code.split_once('.') else {
        return false;
    };
    match market {
        "US" => {
            exchange.eq_ignore_ascii_case("US")
                && (1..=12).contains(&id.len())
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
        }
        "CN" => {
            (exchange.eq_ignore_ascii_case("SH") || exchange.eq_ignore_ascii_case("SZ"))
                && id.len() == 6
                && id.bytes().all(|b| b.is_ascii_digit())
        }
        _ => false,
    }
}

pub struct Token<'a> {
    pub span: std::ops::Range<usize>,
    pub key: &'a str,
    pub label: Option<&'a str>,
}

// Byte ranges are safe to slice. The web client converts them to UTF-16 for the DOM.
pub fn tokens(field: &str) -> impl Iterator<Item = Token<'_>> {
    let mut cursor = 0;
    std::iter::from_fn(move || loop {
        let start = cursor + field[cursor..].find("[[")?;
        cursor = start + 1;
        let tail = &field[start + 2..];
        // Bound malformed suffixes and allow overlapping openings, e.g. [[[US.AAPL]].
        let Some((i, ']')) = tail
            .char_indices()
            .take(201)
            .find(|(_, c)| matches!(c, '[' | ']' | '\r' | '\n'))
        else {
            continue;
        };
        if !tail[i..].starts_with("]]") {
            continue;
        }
        let payload = &tail[..i];
        let (key, label) = payload
            .split_once('|')
            .map_or((payload, None), |(k, v)| (k, Some(v)));
        if label.is_some_and(|v| v.is_empty() || v.contains('|')) {
            continue;
        }
        let token = Token {
            span: start..start + 4 + i,
            key,
            label,
        };
        cursor = token.span.end;
        return Some(token);
    })
}
