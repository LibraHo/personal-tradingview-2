//! Shared stock and option identity checks for plans, fills and positions.
pub fn symbol(code: &str, market: &str) -> bool {
    let Some((venue, suffix)) = code.split_once('.') else {
        return false;
    };
    if market == "CN" {
        return matches!(venue, "SH" | "SZ" | "BJ")
            && suffix.len() == 6
            && suffix.bytes().all(|b| b.is_ascii_digit());
    }
    let bytes = suffix.as_bytes();
    if venue != "US"
        || !(1..=16).contains(&bytes.len())
        || !bytes[0].is_ascii_uppercase()
        || !bytes
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
    {
        return false;
    }
    // The book filter takes an underlying; option contract identifiers have a six-digit expiry and strike.
    !bytes
        .iter()
        .rposition(|b| matches!(b, b'C' | b'P'))
        .is_some_and(|i| {
            i >= 7
                && (1..=10).contains(&(bytes.len() - i - 1))
                && bytes[i - 6..i].iter().all(u8::is_ascii_digit)
                && bytes[i + 1..].iter().all(u8::is_ascii_digit)
        })
}

pub fn instrument_error(
    market: &str,
    symbol_code: &str,
    code: &str,
    stock: bool,
    expiry: Option<&str>,
    strike: Option<f64>,
    right: Option<&str>,
) -> Option<&'static str> {
    if !symbol(symbol_code, market) {
        return Some("请填写当前市场的标的代码");
    }
    if stock {
        return (code != symbol_code || expiry.is_some() || strike.is_some() || right.is_some())
            .then_some("正股代码须与标的相同，且不能带期权字段");
    }
    let (Some(expiry), Some(strike), Some(right)) = (expiry, strike, right) else {
        return Some("期权须提供独立合约代码、到期日、行权价和认购/认沽");
    };
    if code == symbol_code {
        return Some("期权须提供独立合约代码、到期日、行权价和认购/认沽");
    }
    if market == "US" {
        let valid = code
            .strip_prefix(symbol_code)
            .and_then(|suffix| suffix.rsplit_once(right))
            .is_some_and(|(prefix, amount)| {
                prefix
                    .strip_suffix(expiry)
                    .is_some_and(|adjusted| adjusted.bytes().all(|c| c.is_ascii_digit()))
                    && (1..=10).contains(&amount.len())
                    && amount.bytes().all(|c| c.is_ascii_digit())
                    && amount
                        .parse::<u64>()
                        .is_ok_and(|v| v as f64 / 1000. == strike)
            });
        return (!valid).then_some("期权合约代码与标的、到期日、行权价或方向不一致");
    }
    let valid = code.split_once('.').is_some_and(|(venue, id)| {
        matches!(venue, "SH" | "SZ") && id.len() == 8 && id.bytes().all(|c| c.is_ascii_digit())
    });
    (!valid).then_some("A 股期权代码格式应为 SH. 或 SZ. 加八位合约代码")
}
