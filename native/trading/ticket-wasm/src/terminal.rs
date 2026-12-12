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
    quick_requested: bool,
    account_epoch: u32,
    preview_expiry: f64,
    preview: bool,
    refreshing: bool,
    read_epoch: u32,
    acting: bool,
    deadline: f64,
}
thread_local! {
    static DESK:Cell<Desk>=Cell::new(Desk::default());
    static PREVIEW_ID:RefCell<String>=const{RefCell::new(String::new())};
}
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
    update(|d| {
        d.quick = value;
        if !value {
            d.quick_requested = false;
        }
    })
}
#[no_mangle]
pub extern "C" fn desk_generation() -> u32 {
    DESK.with(|d| d.get().generation)
}

// Ticket resets also happen on symbol changes. Keep the account epoch
// separate so an uncertain result can still block other tickets on that account.
#[no_mangle]
pub extern "C" fn desk_leave_account() {
    desk_reset();
    update(|d| {
        d.refreshing = false;
        d.account_epoch = d.account_epoch.wrapping_add(1);
    })
}
#[no_mangle]
pub extern "C" fn desk_account_epoch() -> u32 {
    DESK.with(|d| d.get().account_epoch)
}
#[no_mangle]
pub extern "C" fn desk_selection() {
    for i in 0..num("accounts.length") as usize {
        let env = format!("accounts.{i}.trd_env");
        if yes("account")
            && identical(&format!("accounts.{i}.acc_id"), "account")
            && one_of(&env, &["REAL", "SIMULATE"])
        {
            flag("selected");
            copy("env", &env);
            return;
        }
    }
    text("env", "SIMULATE");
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
        && num("unlock.expires").is_finite()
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
    let acknowledge = eq(&format!("{key}.state"), "UNKNOWN")
        && !yes("busy")
        && num("now") - num(&format!("{key}.created")) >= 60.;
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
        d.quick_requested = d.quick && !yes("hidden");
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
    if !num("now").is_finite() || !num("expires").is_finite() || num("expires") <= num("now") {
        fail("预览已过期，请重新核对订单");
        return false;
    }
    true
}
// Compare the submitted ticket, not the chart symbol: ledger shortcuts and
// option orders can legitimately target a different instrument. The gateway
// canonicalizes codes and order IDs and omits unused ticket fields.
fn matches_ticket() -> bool {
    if !identical("action", "request.action") {
        return false;
    }
    let same_id = || yes("request.order_id") && eq("order.order_id", &field("request.order_id"));
    match field("action").as_str() {
        "CANCEL" => return same_id(),
        "MODIFY" if same_id() => {}
        "PLACE" if !yes("order.order_id") => {}
        _ => return false,
    }
    let matches = |key: &str| identical(&format!("request.{key}"), &format!("order.{key}"));
    if !yes("request.code")
        || !eq("order.code", &field("request.code").to_ascii_uppercase())
        || !["side", "qty", "session", "time_in_force", "order_type"]
            .iter()
            .all(|key| matches(key))
        || yes("request.close_position") != yes("order.close_position")
        || yes("request.protection") != yes("order.protection")
    {
        return false;
    }
    if yes("request.protection") {
        if !matches("protection.mode")
            || !matches("protection.trigger_price")
            || num("request.protection.percent") != num("order.protection.percent")
            || (eq("order.protection.mode", "STOP_LIMIT")
                && num("request.protection.tolerance") != num("order.protection.tolerance"))
        {
            return false;
        }
    }
    match field("order.order_type").as_str() {
        "NORMAL" => matches("price"),
        "MARKET" => true,
        "STOP" => matches("aux_price"),
        "STOP_LIMIT" => matches("aux_price") && matches("price"),
        "TRAILING_STOP" => matches("trail_type") && matches("trail_value"),
        "TRAILING_STOP_LIMIT" => {
            matches("trail_type") && matches("trail_value") && matches("trail_spread")
        }
        _ => false,
    }
}

fn preview_labels() {
    if yes("order.aux_price") {
        let trigger = num("order.aux_price");
        text(
            "trigger",
            &if trigger < 1. {
                format!("${trigger:.4}")
            } else {
                format!("${trigger:.2}")
            },
        );
    }
    if yes("order.protection") {
        // Fixed option triggers take priority over the legacy percent field.
        let basis = if yes("order.protection.trigger_price") {
            format!("固定触发价 ${:.2}", num("order.protection.trigger_price"))
        } else {
            format!("按新增成交均价下浮 {}%", field("order.protection.percent"))
        };
        text("protectionBasis", &basis);
    }
}

#[no_mangle]
pub extern "C" fn desk_preview(token: u32) {
    update(|d| {
        if !valid_preview(d, token) {
            return;
        }
        if !matches_ticket() {
            d.preview = false;
            d.quick_requested = false;
            fail("预览内容与请求不符，已取消本次提交，请重新核对订单");
            return;
        }
        if !yes("preview_id") {
            fail("订单预览编号缺失，请重新预览");
            return;
        }
        PREVIEW_ID.with(|id| id.replace(field("preview_id")));
        d.preview_expiry = num("expires");
        d.preview = true;
        preview_labels();
        // Losing visibility disarms quick mode, including an in-flight preview.
        if d.quick && d.quick_requested && !yes("hidden") {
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
        if d.preview_expiry != num("expires")
            || !PREVIEW_ID.with(|id| eq("preview_id", &id.borrow()))
        {
            fail("订单预览已变化，请重新预览");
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
    let desk = DESK.with(Cell::get);
    if yes("token")
        && (!desk.preview
            || !current(&desk, num("token") as u32)
            || !identical("order.acc_id", "account")
            || !identical("order.env", "env")
            || desk.preview_expiry != num("expires")
            || !PREVIEW_ID.with(|id| eq("preview_id", &id.borrow())))
    {
        flag("expired");
        return;
    }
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
fn operation_name(key: &str) -> &'static str {
    if eq(key, "CANCEL") {
        "撤单"
    } else if eq(key, "MODIFY") {
        "改单"
    } else {
        "下单"
    }
}
fn warn_pending(key: &str) -> bool {
    if !pending(key) {
        return false;
    }
    text(
        "warning",
        "结果待核对：不要重复下单。请在操作流水核对券商记录。",
    );
    true
}

#[no_mangle]
pub extern "C" fn desk_result() {
    text("status", super::ledger::operation_state(&field("state")));
    text("operation", operation_name("kind"));
    warn_pending("state");
}

// A commit already sent to the broker may outlive the ticket that created it.
// Never change the new ticket or move a receipt into another account's journal.
#[no_mangle]
pub extern "C" fn desk_receipt(epoch: u32, token: u32) {
    if epoch != desk_account_epoch() || !yes("authenticated") || !yes("selected") {
        return;
    }
    if !yes("operation_id")
        || !identical("reply.id", "operation_id")
        || !identical("reply.payload.acc_id", "account")
        || !identical("reply.payload.env", "env")
        || !one_of(
            "reply.state",
            &[
                "SENDING",
                "ACCEPTED",
                "REJECTED",
                "UNKNOWN",
                "RECONCILED",
                "MANUALLY_REVIEWED",
            ],
        )
    {
        text(
            "warning",
            "操作回执与请求不符，请在操作流水核对券商记录，不要重复下单。",
        );
        return;
    }
    copy("row", "reply");
    let unresolved = warn_pending("reply.state");
    if eq("mode", "commit") {
        if token == desk_generation() {
            flag("finish");
            let operation = operation_name("reply.kind");
            text(
                "notice",
                &format!(
                    "{} · {} · {operation}。成交状态请查看订单。",
                    super::ledger::operation_state(&field("reply.state")),
                    field("reply.payload.code")
                ),
            );
        }
    } else if !unresolved {
        let notice = match field("reply.state").as_str() {
            "MANUALLY_REVIEWED" => "已记录人工核对，不会重发原操作",
            "RECONCILED" | "ACCEPTED" => "已找到券商记录",
            _ => "操作已拒绝，请查看操作流水",
        };
        text("notice", notice);
    }
}
