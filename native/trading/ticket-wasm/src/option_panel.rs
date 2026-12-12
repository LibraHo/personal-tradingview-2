//! Request ownership for one mounted option ticket. The host owns the network,
//! DOM and original reply objects. Late replies cannot mutate a different ticket.
use super::{copy, eq, escape, field, flag, num, number, stock, text, yes};
use std::cell::Cell;
thread_local! {static EPOCHS:Cell<[u32;4]>=const{Cell::new([0;4])};}
const QUOTE: usize = 0;
const DATES: usize = 1;
const CHAIN: usize = 2;
const NEAREST: usize = 3;
const SIZE: usize = 4;
fn request(kind: usize) -> String {
    let param = |key: &str| escape(&field(key), true);
    match kind {
        QUOTE => format!("quote?code={}", escape(&field("value"), false)),
        DATES => format!("options?code={}", escape(&stock(), false)),
        CHAIN => format!(
            "options?code={}&expiry={}",
            escape(&stock(), true),
            param("value")
        ),
        NEAREST => format!(
            "options/nearest?code={}&expiry={}&direction={}",
            escape(&stock(), true),
            param("expiry"),
            param("value")
        ),
        SIZE => format!(
            "options/size?acc_id={}&env={}&code={}&side={}&fraction={}&price={}",
            param("account"),
            param("env"),
            param("code"),
            param("side"),
            param("fraction"),
            param("limit")
        ),
        _ => unreachable!(),
    }
}

#[no_mangle]
pub extern "C" fn option_code() -> bool {
    is_option(&field("code"))
}

pub(super) fn is_option(value: &str) -> bool {
    let Some(suffix) = value.strip_prefix("US.") else {
        return false;
    };
    let bytes = suffix.as_bytes();
    let Some(right) = bytes.iter().rposition(|c| matches!(c, b'C' | b'P')) else {
        return false;
    };
    if !(7..=18).contains(&right) || !(1..=10).contains(&(bytes.len() - right - 1)) {
        return false;
    }
    let root = &bytes[..right - 6];
    root[0].is_ascii_uppercase()
        && root
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'.')
        && bytes[right - 6..right].iter().all(u8::is_ascii_digit)
        && bytes[right + 1..].iter().all(u8::is_ascii_digit)
}

/// Retain the SDK order for equal strikes. Nonstandard contracts remain
/// visible in the manual picker, even though nearest only chooses standard ones.
#[no_mangle]
pub extern "C" fn option_choices(count: usize) -> usize {
    let mut rows = Vec::new();
    for i in 0..count {
        if super::terminal::identical(&format!("contracts.{i}.option_type"), "direction") {
            rows.push((i, num(&format!("contracts.{i}.strike_price"))));
        }
    }
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (target, (source, _)) in rows.iter().enumerate() {
        copy(&format!("items.{target}"), &format!("contracts.{source}"));
    }
    rows.len()
}

fn slot(kind: usize) -> usize {
    match kind {
        QUOTE => 0,
        DATES => 1,
        CHAIN | NEAREST => 2,
        SIZE => 3,
        _ => unreachable!(),
    }
}
fn advance(kind: usize) -> u32 {
    EPOCHS.with(|epochs| {
        let mut ids = epochs.get();
        let i = slot(kind);
        ids[i] = ids[i].wrapping_add(1).max(1);
        epochs.set(ids);
        ids[i]
    })
}
fn clear_quote() {
    copy("quote", "nil");
    for key in ["code", "limit", "stopPrice", "error"] {
        text(key, "")
    }
    copy("loading", "no");
}
#[no_mangle]
pub extern "C" fn option_panel_reset(unmount: bool) {
    for kind in [QUOTE, DATES, CHAIN, SIZE] {
        advance(kind);
    }
    if unmount {
        return;
    }
    clear_quote();
    copy("dates", "emptyDates");
    copy("contracts", "emptyContracts");
    for key in ["sizing", "nearest"] {
        copy(key, "nil")
    }
    for key in ["expiry", "fraction"] {
        text(key, "")
    }
    for key in ["catalogLoading", "sizingLoading"] {
        copy(key, "no")
    }
}
#[no_mangle]
pub extern "C" fn option_panel_begin(kind: usize) -> u32 {
    let token = advance(kind);
    match kind {
        QUOTE => {
            clear_quote();
            copy("code", "value");
            if !yes("value") {
                return 0;
            }
            flag("loading");
        }
        DATES | CHAIN => {
            if kind == DATES {
                advance(CHAIN);
                copy("dates", "emptyDates");
                text("expiry", "")
            } else {
                copy("expiry", "value")
            }
            advance(QUOTE);
            clear_quote();
            copy("contracts", "emptyContracts");
            copy("nearest", "nil");
            if kind == CHAIN && !yes("value") {
                return 0;
            }
            flag("catalogLoading");
        }
        NEAREST => {
            copy("direction", "value");
            flag("loading");
            text("error", "")
        }
        SIZE => {
            copy("sizing", "nil");
            copy("sizingLoading", "no");
            if !yes("fraction") || !yes("account") || !yes("validQuote") || !(num("limit") > 0.) {
                return 0;
            }
            flag("sizingLoading");
        }
        _ => unreachable!(),
    }
    text("path", &request(kind));
    if kind == SIZE {
        number("delay", 250.);
    }
    token
}
#[no_mangle]
pub extern "C" fn option_panel_cancel_size(token: u32) {
    if EPOCHS.with(|v| v.get()[slot(SIZE)]) == token {
        advance(SIZE);
    }
}
#[no_mangle]
pub extern "C" fn option_panel_finish(kind: usize, token: u32, success: bool) -> bool {
    if token == 0 || EPOCHS.with(|v| v.get()[slot(kind)]) != token {
        return false;
    }
    match kind {
        DATES | CHAIN => copy("catalogLoading", "no"),
        QUOTE => copy("loading", "no"),
        SIZE => copy("sizingLoading", "no"),
        _ => (),
    }
    if !success {
        copy("error", "message");
        if kind == NEAREST {
            copy("loading", "no")
        }
        if kind == SIZE {
            number("qty", 0.)
        }
        return true;
    }
    match kind {
        QUOTE => {
            copy("quote", "reply");
            if yes("fill") {
                let price = num(if eq("side", "BUY") {
                    "reply.ask_price"
                } else {
                    "reply.bid_price"
                });
                if price > 0. {
                    super::fixed_text("limit", price, 2)
                }
            }
        }
        DATES => {
            copy("dates", "reply.expirations");
            if !yes("reply.expirations.length") {
                text("error", &format!("{} 暂无可选到期日", stock()))
            }
        }
        CHAIN => copy("contracts", "reply.contracts"),
        NEAREST if !yes("reply.contract.code") => {
            copy("loading", "no");
            copy("nearest", "nil");
            text("error", "未找到可用的期权合约");
        }
        NEAREST => {
            copy("nearest", "reply");
            copy("nextQuote", "reply.contract.code");
        }
        SIZE => {
            copy("sizing", "reply");
            copy("qty", "reply.qty");
            text("error", "")
        }
        _ => unreachable!(),
    }
    true
}

/// Decisions for a rendered ticket. The gateway still authorizes each submitted order.
#[no_mangle]
pub extern "C" fn option_panel_controls() {
    let quoted = yes("validQuote");
    let buy = eq("side", "BUY");
    let sell = eq("side", "SELL");
    let live = eq("env", "REAL");
    let qty = num("qty");
    let limit = num("limit");
    let held = num("position.can_sell_qty");
    let available = if held.is_nan() { 0. } else { held.floor() };
    let reading = yes("loading");
    let sizing = yes("sizingLoading");
    let stop = yes("stopRequested");
    let valid_stop = yes("stopValid");
    let ready = yes("canTrade")
        && !yes("busy")
        && !reading
        && !sizing
        && quoted
        && limit > 0.
        && yes("integerQty")
        && qty > 0.
        && (!yes("fraction") || yes("sizing"));

    if ready && !(sell && available < qty) && !(buy && stop && (!valid_stop || !live)) {
        flag("submit");
    }
    if ready && num("position.qty") == available && available >= 1. {
        flag("close");
    }
    if yes("canTrade")
        && live
        && quoted
        && valid_stop
        && !(qty < 1. || qty > available)
        && !reading
        && !sizing
    {
        flag("holdingStop");
    }
    if quoted && limit > 0. && yes("account") && !reading {
        flag("fraction");
    }
    let basis = if buy {
        limit
    } else {
        num("position.cost_price")
    };
    if live && basis > 0. {
        number("stopBasis", basis);
    }
    let multiplier = if quoted {
        num("quote.option_contract_multiplier")
    } else {
        0.
    };
    number("multiplier", multiplier);
    if quoted && multiplier > 0. && limit > 0. {
        number("premium", qty * limit * multiplier);
    }
    if quoted {
        let bid = num("quote.bid_price");
        let ask = num("quote.ask_price");
        if bid > 0. {
            super::fixed_text("bid", bid, 2);
        }
        if ask > 0. {
            super::fixed_text("ask", ask, 2);
        }
        if bid > 0. && ask > 0. {
            super::fixed_text("mid", (bid + ask) / 2., 2);
        }
    }
}
