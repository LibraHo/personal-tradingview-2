//! Request ownership for one mounted option ticket. The host owns the network,
//! DOM and original reply objects. Late replies cannot mutate a different ticket.
use super::{copy, eq, flag, num, number, text, yes};
use std::cell::Cell;
thread_local! {static EPOCHS:Cell<[u32;4]>=const{Cell::new([0;4])};}
const QUOTE: usize = 0;
const DATES: usize = 1;
const CHAIN: usize = 2;
const NEAREST: usize = 3;
const SIZE: usize = 4;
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
            if !yes("hasDates") {
                copy("error", "emptyMessage")
            }
        }
        CHAIN => copy("contracts", "reply.contracts"),
        NEAREST => copy("nearest", "reply"),
        SIZE => {
            copy("sizing", "reply");
            copy("qty", "reply.qty");
            text("error", "")
        }
        _ => unreachable!(),
    }
    true
}
