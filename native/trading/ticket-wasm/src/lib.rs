//! Build browser preview requests. Only the caller can send the returned object.
//! The host supplies ECMAScript property access, Number and toFixed intrinsics.
mod ledger;
mod option_panel;
mod terminal;

#[link(wasm_import_module = "ticket")]
extern "C" {
    fn get_text(key: *const u8, len: usize, out: *mut u8, capacity: usize, format: u32) -> usize;
    fn get_number(p: *const u8, n: usize) -> f64;
    fn get_bool(p: *const u8, n: usize) -> bool;
    fn equals(p: *const u8, n: usize, v: *const u8, m: usize) -> bool;
    fn copy_value(k: *const u8, n: usize, p: *const u8, m: usize);
    fn set_text(k: *const u8, n: usize, v: *const u8, m: usize);
    fn set_number(k: *const u8, n: usize, v: f64);
    fn set_true(k: *const u8, n: usize);
    fn fixed_number(value: f64, digits: u32) -> f64;
    fn set_fixed(key: *const u8, len: usize, value: f64, digits: u32);
    fn reject(p: *const u8, n: usize);
}

fn field(key: &str) -> String {
    formatted(key, 0)
}

fn formatted(key: &str, format: u32) -> String {
    let read = |bytes: &mut [u8]| unsafe {
        get_text(
            key.as_ptr(),
            key.len(),
            bytes.as_mut_ptr(),
            bytes.len(),
            format,
        )
    };
    let mut short = [0; 96];
    let len = read(&mut short);
    if len <= short.len() {
        return String::from_utf8_lossy(&short[..len]).into_owned();
    }
    let mut bytes = vec![0; len];
    read(&mut bytes);
    String::from_utf8(bytes).unwrap_or_default()
}

fn stock() -> String {
    let ticker = field("ticker");
    if ticker.starts_with("US.") {
        ticker
    } else {
        format!("US.{ticker}")
    }
}

// The original single-code endpoints use encodeURIComponent. Multi-field
// queries are form encoded, so a space is '+' and a literal '+' is '%2B'.
fn escape(value: &str, form: bool) -> String {
    use std::fmt::Write;
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || b"*-._".contains(&byte)
            || (!form && b"!'()~".contains(&byte))
        {
            encoded.push(byte as char);
        } else if form && byte == b' ' {
            encoded.push('+');
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

fn num(p: &str) -> f64 {
    unsafe { get_number(p.as_ptr(), p.len()) }
}
fn yes(p: &str) -> bool {
    unsafe { get_bool(p.as_ptr(), p.len()) }
}
fn eq(p: &str, v: &str) -> bool {
    unsafe { equals(p.as_ptr(), p.len(), v.as_ptr(), v.len()) }
}
fn copy(k: &str, p: &str) {
    unsafe { copy_value(k.as_ptr(), k.len(), p.as_ptr(), p.len()) }
}
fn text(k: &str, v: &str) {
    unsafe { set_text(k.as_ptr(), k.len(), v.as_ptr(), v.len()) }
}
fn number(k: &str, v: f64) {
    unsafe { set_number(k.as_ptr(), k.len(), v) }
}
fn flag(k: &str) {
    unsafe { set_true(k.as_ptr(), k.len()) }
}
fn fixed_text(key: &str, value: f64, digits: u32) {
    unsafe { set_fixed(key.as_ptr(), key.len(), value, digits) }
}
fn fail(message: &str) {
    unsafe { reject(message.as_ptr(), message.len()) }
}

fn limit_order() {
    text("action", "PLACE");
    copy("code", "code");
    text("order_type", "NORMAL");
    text("session", "RTH");
    text("time_in_force", "DAY");
}

fn rounded(value: f64) -> f64 {
    unsafe { fixed_number(value, if value >= 1.0 { 2 } else { 4 }) }
}

fn floor_price(value: f64) -> f64 {
    let scale = if value >= 1.0 { 100.0 } else { 10000.0 };
    (value * scale + 1e-8).floor() / scale
}

#[no_mangle]
pub extern "C" fn stock_ticket() {
    text("action", if yes("editing") { "MODIFY" } else { "PLACE" });
    copy("order_id", "editing.order_id");
    for field in ["code", "side", "session"] {
        copy(field, field);
    }
    for (key, source) in [
        ("order_type", "kind"),
        ("time_in_force", "tif"),
        ("trail_type", "trailType"),
    ] {
        copy(key, source);
    }
    for (key, source) in [
        ("qty", "qty"),
        ("price", "limit"),
        ("aux_price", "trigger"),
        ("trail_value", "trail"),
        ("trail_spread", "spread"),
    ] {
        number(key, num(source));
    }
}

#[no_mangle]
pub extern "C" fn sell_fraction() {
    limit_order();
    text("side", "SELL");
    number(
        "qty",
        (num("position.can_sell_qty") * num("fraction")).floor(),
    );
    number("price", rounded(num("position.nominal_price")));
    if !yes("option") && !eq("env", "SIMULATE") {
        copy("session", "session");
        copy("time_in_force", "tif");
    }
}

#[no_mangle]
pub extern "C" fn sell_stop() {
    limit_order();
    text("side", "SELL");
    text("order_type", "STOP");
    text("time_in_force", "GTC");
    number("qty", num("position.can_sell_qty").floor());
    number(
        "aux_price",
        rounded(num("position.nominal_price") * (1.0 - num("percent") / 100.0)),
    );
}

#[no_mangle]
pub extern "C" fn template_buy() {
    limit_order();
    text("side", "BUY");
    number("qty", num("template.qty"));
    number("price", num("limit"));
    copy("protection", "template");
}

#[no_mangle]
pub extern "C" fn template_stop() {
    let pct = num("template.percent");
    let tolerance = num("template.tolerance");
    if !pct.is_finite() || pct <= 0.0 || pct >= 100.0 || !tolerance.is_finite() || tolerance < 0.0 {
        return fail("止损比例须在 0 和 100 之间，美元容限不得为负");
    }
    let cost = num("position.cost_price");
    if !yes("position.cost_price_valid") || cost <= 0.0 {
        return fail("券商未提供有效持仓成本，请手动输入止损触发价");
    }
    limit_order();
    text("side", "SELL");
    copy("order_type", "template.mode");
    text("time_in_force", "GTC");
    let trigger = floor_price(cost * (1.0 - pct / 100.0));
    number("aux_price", trigger);
    number("qty", num("position.can_sell_qty").floor());
    number(
        "price",
        if eq("template.mode", "STOP_LIMIT") {
            floor_price(trigger - tolerance)
        } else {
            0.0
        },
    );
}

#[no_mangle]
pub extern "C" fn close_stock() {
    limit_order();
    text("side", "SELL");
    number("qty", num("position.qty"));
    number("price", num("limit"));
    copy("order_type", "kind");
    if !eq("kind", "MARKET") {
        copy("session", "session");
    }
    flag("close_position");
}

#[no_mangle]
pub extern "C" fn cancel_ticket() {
    text("action", "CANCEL");
    copy("order_id", "order_id");
}

#[no_mangle]
pub extern "C" fn ticket_cents(value: f64) -> f64 {
    (value * 100.0 + 1e-8).floor() / 100.0
}

#[no_mangle]
pub extern "C" fn option_stop_valid(price: f64, tolerance: f64, market: bool) -> bool {
    price.is_finite()
        && price > 0.0
        && price == ticket_cents(price)
        && (market
            || (tolerance.is_finite()
                && tolerance >= 0.0
                && tolerance == ticket_cents(tolerance)
                && ticket_cents(price - tolerance) > 0.0))
}

#[no_mangle]
pub extern "C" fn option_ticket() {
    text("action", "PLACE");
    copy("code", "code");
    copy("side", "side");
    copy("qty", "qty");
    number("price", num("limit"));
    text("order_type", "NORMAL");
    text("session", "RTH");
    text("time_in_force", "DAY");
    if yes("close") {
        flag("close_position");
    }
    if eq("side", "BUY") && yes("stopRequested") {
        let trigger = num("stopPrice");
        let tolerance = num("tolerance");
        if !option_stop_valid(trigger, tolerance, eq("stopMode", "STOP")) {
            return fail("止损价须大于零且最多两位小数；容限不得导致卖出限价不大于零");
        }
        if !eq("env", "REAL") {
            return fail("模拟账户不支持止损，请清空止损价或切换实盘");
        }
        text("protection.name", "期权快捷止损");
        number("protection.percent", 2.5);
        copy("protection.mode", "stopMode");
        number("protection.tolerance", tolerance);
        number("protection.trigger_price", trigger);
    }
}

#[no_mangle]
pub extern "C" fn option_holding_stop() {
    text("action", "PLACE");
    copy("code", "code");
    text("side", "SELL");
    copy("qty", "qty");
    copy("order_type", "stopMode");
    let trigger = num("stopPrice");
    number("aux_price", trigger);
    number(
        "price",
        if eq("stopMode", "STOP_LIMIT") {
            ticket_cents(trigger - num("tolerance"))
        } else {
            0.0
        },
    );
    text("session", "RTH");
    text("time_in_force", "DAY");
}
