//! One instance per trading desk. Browser I/O stays in the host, while the
//! right to use a preview belongs to one account and one ticket generation.
use super::{copy, eq, escape, fail, field, flag, num, number, stock, text, yes};
use std::cell::{Cell, RefCell};
#[path = "../../src/order_types.rs"]
mod order_types;

#[link(wasm_import_module = "ticket")]
extern "C" {
    fn same(a: *const u8, n: usize, b: *const u8, m: usize) -> bool;
}
pub(super) fn identical(a: &str, b: &str) -> bool {
    unsafe { same(a.as_ptr(), a.len(), b.as_ptr(), b.len()) }
}
fn one_of(key: &str, values: &[&str]) -> bool {
    values.iter().any(|s| eq(key, s))
}
fn pending(key: &str) -> bool {
    one_of(key, &["SENDING", "UNKNOWN"])
}
#[derive(Default, Clone, Copy)]
struct Desk {
    generation: u32,
    quick: bool,
    preview: bool,
    refreshing: bool,
    read_epoch: u32,
    acting: bool,
    deadline: f64,
}
thread_local! {static DESK:Cell<Desk>=Cell::new(Desk::default());}
fn update<T>(op: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with(|state| {
        let mut desk = state.get();
        let result = op(&mut desk);
        state.set(desk);
        result
    })
}

#[no_mangle]
pub extern "C" fn desk_reset() {
    update(|d| {
        d.generation = d.generation.wrapping_add(1).max(1);
        d.quick = false;
        d.preview = false;
    })
}
#[no_mangle]
pub extern "C" fn desk_quick(value: bool) {
    update(|d| d.quick = value)
}
#[no_mangle]
pub extern "C" fn desk_generation() -> u32 {
    DESK.with(|d| d.get().generation)
}

#[no_mangle]
pub extern "C" fn desk_begin_read() -> u32 {
    update(|d| {
        if !yes("authenticated") || d.refreshing || d.acting {
            return 0;
        }
        d.read_epoch = d.read_epoch.wrapping_add(1).max(1);
        d.refreshing = true;
        text("state", "state");
        if yes("selected") && yes("account") {
            let query = format!(
                "acc_id={}&env={}",
                escape(&field("account"), false),
                escape(&field("env"), false)
            );
            for endpoint in ["snapshot", "journal"] {
                text(endpoint, &format!("{endpoint}?{query}"));
            }
        }
        d.read_epoch
    })
}

// Account reads are independent of preview changes. Even A -> B -> A must
// reject the first A response and leave the current read lock intact.
#[no_mangle]
pub extern "C" fn desk_read_current(token: u32) -> bool {
    let d = DESK.with(Cell::get);
    d.refreshing && d.read_epoch == token
}
#[no_mangle]
pub extern "C" fn desk_finish_read(token: u32) {
    update(|d| {
        if d.read_epoch == token {
            d.refreshing = false;
        }
    })
}
#[no_mangle]
pub extern "C" fn desk_cancel_read() {
    update(|d| d.refreshing = false)
}

// Normalizing an unprefixed ticker changes the form generation. Keep the
// quote alive only for that transition, never for a subsequent symbol switch.
thread_local! { static QUOTE:RefCell<Option<String>>=const{RefCell::new(None)}; }
#[no_mangle]
pub extern "C" fn desk_begin_quote(generation: u32) {
    if generation != desk_generation() || !yes("authenticated") {
        return;
    }
    let code = stock();
    text("code", &code);
    text("path", &format!("quote?code={}", escape(&code, false)));
    QUOTE.with(|q| q.replace(Some(code)));
}
#[no_mangle]
pub extern "C" fn desk_quote_context() {
    QUOTE.with(|q| {
        let mut pending = q.borrow_mut();
        if let Some(code) = pending.as_ref() {
            if !eq("symbol", code) {
                *pending = None;
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn desk_quote_current() -> bool {
    QUOTE.with(|q| q.borrow().is_some())
}
#[no_mangle]
pub extern "C" fn desk_finish_quote() {
    if let Some(code) = QUOTE.with(|q| q.take()) {
        if yes("reply.code") && !eq("reply.code", &code) {
            fail("行情代码与请求不一致，请重新读取");
            return;
        }
        copy("quote", "reply");
        if !yes("followTicket") {
            copy("limit", "reply.last_price");
        }
    }
}
#[no_mangle]
pub extern "C" fn desk_action(now: f64) -> bool {
    update(|d| {
        if d.acting {
            return false;
        }
        d.acting = true;
        d.deadline = now + 16000.;
        true
    })
}
#[no_mangle]
pub extern "C" fn desk_wait(now: f64) -> bool {
    let d = DESK.with(Cell::get);
    if !d.refreshing {
        return false;
    }
    if now < d.deadline {
        return true;
    }
    fail("账户刷新仍在进行，请稍后操作");
    false
}
#[no_mangle]
pub extern "C" fn desk_end() {
    update(|d| d.acting = false)
}

fn unlocked() -> bool {
    eq("env", "REAL")
        && yes("account")
        && identical("unlock.acc_id", "account")
        && num("unlock.expires") > num("now")
}
fn can_trade() -> bool {
    yes("authenticated")
        && yes("account")
        && yes("selected")
        && (eq("env", "SIMULATE") || unlocked())
}
fn available() -> bool {
    can_trade() && !yes("blocked")
}

#[no_mangle]
pub extern "C" fn desk_account() {
    let mut simulation = None;
    for i in 0..num("accounts.length") as usize {
        let id = format!("accounts.{i}.acc_id");
        if identical(&id, "previous") {
            copy("account", &id);
            return;
        }
        if simulation.is_none() && eq(&format!("accounts.{i}.trd_env"), "SIMULATE") {
            simulation = Some(id);
        }
    }
    if let Some(id) = simulation {
        copy("account", &id)
    } else {
        text("account", "")
    }
}

#[no_mangle]
pub extern "C" fn desk_status() {
    if unlocked() {
        flag("unlocked");
        number(
            "minutes",
            ((num("unlock.expires") - num("now")) / 60.).ceil(),
        );
    }
    if can_trade() {
        flag("canTrade");
    }
    let blocked =
        (0..num("journal.length") as usize).any(|i| pending(&format!("journal.{i}.state")));
    if blocked {
        flag("blocked");
    }
    if can_trade() && !blocked && !yes("busy") {
        flag("enabled");
        if unlocked() {
            flag("realEnabled");
        }
    }
}
pub(super) fn order_actions(key: &str) -> (bool, bool) {
    let cancel = yes("enabled") && one_of(&format!("{key}.order_status"), order_types::ACTIVE);
    let modify = cancel && one_of(&format!("{key}.order_type"), order_types::MODIFIABLE);
    (cancel, modify)
}

pub(super) fn journal_actions(key: &str) -> (bool, bool) {
    let unresolved = pending(&format!("{key}.state"));
    let acknowledge =
        unresolved && !yes("busy") && num("now") - num(&format!("{key}.created")) >= 60.;
    (unresolved, acknowledge)
}

#[no_mangle]
pub extern "C" fn desk_order_row() {
    let (cancel, modify) = order_actions("order");
    if cancel {
        flag("cancel");
    }
    if modify {
        flag("modify");
    }
}
#[no_mangle]
pub extern "C" fn desk_journal_row() {
    let (unresolved, acknowledge) = journal_actions("row");
    if unresolved {
        flag("pending");
    }
    if acknowledge {
        flag("acknowledge");
    }
}
#[no_mangle]
pub extern "C" fn desk_ticket() {
    let real = eq("env", "REAL");
    let option = yes("option");
    let normal = eq("kind", "NORMAL");
    let direct = normal || eq("kind", "MARKET");
    if !option && real && !yes("editing") {
        flag("tif");
        if normal {
            flag("session");
        }
    }
    for &kind in order_types::KINDS {
        let allowed = match kind {
            "NORMAL" => true,
            "MARKET" => !option,
            "STOP" | "STOP_LIMIT" => real,
            _ => real && !option,
        };
        if allowed {
            flag(&format!("kinds.{kind}"));
        }
    }
    if normal || eq("kind", "STOP_LIMIT") {
        flag("limit");
    }
    if one_of("kind", &["STOP", "STOP_LIMIT"]) {
        flag("trigger");
    }
    if one_of("kind", &["TRAILING_STOP", "TRAILING_STOP_LIMIT"]) {
        flag("trail");
    }
    if direct {
        flag("direct");
    }
    if yes("enabled") && !yes("missingLimit") {
        flag("submit");
        if direct {
            flag("buy");
        }
    }
    let price = if normal || yes("limit") {
        num("limit")
    } else {
        num("quote.last_price")
    };
    let qty = num("qty");
    if qty > 0. && price > 0. {
        let multiple = if option {
            num("quote.option_contract_multiplier")
        } else {
            1.
        };
        number(
            "amount",
            if multiple.is_nan() {
                0.
            } else {
                qty * price * multiple
            },
        );
    }
}

#[no_mangle]
pub extern "C" fn desk_presets() {
    let quantities = num("quantities.length") as usize;
    let stops = num("stops.length") as usize;
    if quantities > 6
        || stops > 5
        || (0..quantities).any(|i| {
            let n = num(&format!("quantities.{i}"));
            !n.is_finite() || n.fract() != 0. || n < 1. || n > num("max")
        })
        || (0..stops).any(|i| {
            let n = num(&format!("stops.{i}"));
            !n.is_finite() || n <= 0. || n >= 100.
        })
    {
        fail("股数须为有效整股，止损比例须介于 0 和 100；最多 6 个股数和 5 个比例")
    }
}

fn current(d: &Desk, token: u32) -> bool {
    token != 0 && d.generation == token && identical("expected", "account")
}

#[no_mangle]
pub extern "C" fn desk_request(token: u32) -> u32 {
    update(|d| {
        if !current(d, token) {
            return 0;
        }
        d.preview = false;
        if !available() {
            fail("账户状态已变化，请重新核对");
            return 0;
        }
        if yes("fromBook")
            && (yes("hidden") || !yes("bookPrice") || num("bookPrice") != num("price"))
        {
            fail("盘口已失效，请重新核对限价");
            return 0;
        }
        d.generation = d.generation.wrapping_add(1).max(1);
        d.generation
    })
}

fn valid_preview(d: &Desk, token: u32) -> bool {
    if !current(d, token) || !identical("order.acc_id", "account") || !identical("order.env", "env")
    {
        fail("合约或账户已切换，已取消本次提交，请重新核对");
        return false;
    }
    if !available() {
        fail("账户状态已变化，请重新核对");
        return false;
    }
    if !num("expires").is_finite() || num("expires") <= num("now") {
        fail("预览已过期，请重新核对订单");
        return false;
    }
    true
}
#[no_mangle]
pub extern "C" fn desk_preview(token: u32) {
    update(|d| {
        if !valid_preview(d, token) {
            return;
        }
        d.preview = true;
        // Losing visibility disarms quick mode, including an in-flight preview.
        if d.quick && !yes("hidden") {
            flag("immediate");
        }
    })
}
#[no_mangle]
pub extern "C" fn desk_commit(token: u32) {
    update(|d| {
        if !d.preview || token != d.generation {
            fail("请重新预览订单");
            return;
        }
        d.preview = false;
        if !valid_preview(d, token) {
            return;
        }
        if yes("hidden") {
            fail("请在交易页面重新核对订单");
            return;
        }
        copy("preview_id", "preview_id");
        copy("operation_id", "operation_id");
    })
}
#[no_mangle]
pub extern "C" fn desk_expiry() {
    let seconds = (num("expires") - num("now")).ceil();
    if seconds > 0. && seconds.is_finite() {
        number("seconds", seconds);
        if available() && !yes("busy") {
            flag("submit");
        }
    } else {
        flag("expired");
    }
}
#[no_mangle]
pub extern "C" fn desk_result() {
    text("status", super::ledger::operation_state(&field("state")));
    text(
        "operation",
        if eq("kind", "CANCEL") {
            "撤单"
        } else if eq("kind", "MODIFY") {
            "改单"
        } else {
            "下单"
        },
    );
    if eq("state", "UNKNOWN") {
        text(
            "warning",
            "结果待核对：不要重复下单。请在操作流水核对券商记录。",
        );
    }
}
