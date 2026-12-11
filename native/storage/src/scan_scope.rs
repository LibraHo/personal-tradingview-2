//! Stock and board identifiers accepted by scan scopes and radar directory rows.
pub fn radar_symbol(code: &str, members: bool) -> bool {
    let Some((market, suffix)) = code.split_once('.') else {
        return false;
    };
    if !matches!(market, "SH" | "SZ" | "US") {
        return false;
    }
    if members && market == "US" {
        return (1..=12).contains(&suffix.len())
            && suffix
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'.');
    }
    if members && suffix.len() == 6 && suffix.bytes().all(|c| c.is_ascii_digit()) {
        return true;
    }
    suffix
        .strip_prefix("BK")
        .or_else(|| suffix.strip_prefix("LIST"))
        .is_some_and(|digits| {
            (1..=10).contains(&digits.len()) && digits.bytes().all(|c| c.is_ascii_digit())
        })
}
