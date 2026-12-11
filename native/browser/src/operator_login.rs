//! Operator login presentation. Passwords and setup codes stay in browser controls.
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
struct Form {
    ready: bool,
    setup: bool,
    busy: bool,
}
thread_local! {static FORM:Cell<Form>=Cell::default();}

#[no_mangle]
pub extern "C" fn login_status(ready: bool, setup: bool, busy: bool) {
    FORM.set(Form { ready, setup, busy });
}
#[no_mangle]
pub extern "C" fn login_disabled() -> bool {
    let form = FORM.get();
    !form.ready || form.busy
}
fn field(i: u8) -> &'static str {
    let form = FORM.get();
    match i {
        0 => include_str!("login_card.html"),
        1 if form.setup => "设置交易平台",
        1 => "登录交易平台",
        2 if form.setup => "设置平台密码（至少 12 个字符）",
        2 => "平台密码",
        3 if form.busy => "正在验证…",
        3 if form.setup => "设置并进入",
        3 => "登录",
        4 if form.setup => "new-password",
        4 => "current-password",
        5 if form.setup => "setup",
        5 => "login",
        _ => "",
    }
}
#[no_mangle]
pub extern "C" fn login_text(i: u8) -> *const u8 {
    field(i).as_ptr()
}
#[no_mangle]
pub extern "C" fn login_length(i: u8) -> usize {
    field(i).len()
}
