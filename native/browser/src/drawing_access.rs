//! Presentation and control state for the OpenClaw drawing credential on both settings pages.
//! The credential itself is owned by the browser input, outside WASM memory.
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
struct Access {
    secure: bool,
    token: bool,
    visible: bool,
    notice: u8,
}
thread_local! { static ACCESS: Cell<Access> = Cell::default(); }

#[no_mangle]
pub extern "C" fn drawing_access_init(secure: bool) {
    ACCESS.set(Access {
        secure,
        ..Access::default()
    });
}

// A failed or concurrent read preserves the previous credential, as in the original panel.
#[no_mangle]
pub extern "C" fn drawing_access_result(success: bool, has_token: bool) {
    let mut state = ACCESS.get();
    if success {
        state.token = has_token;
    }
    state.notice = if success { 1 } else { 2 };
    ACCESS.set(state);
}

#[no_mangle]
pub extern "C" fn drawing_access_toggle() {
    let mut state = ACCESS.get();
    state.visible = !state.visible;
    ACCESS.set(state);
}
#[no_mangle]
pub extern "C" fn drawing_access_copied(success: bool) {
    let mut state = ACCESS.get();
    state.notice = if success { 3 } else { 4 };
    ACCESS.set(state);
}
#[no_mangle]
pub extern "C" fn drawing_access_close() {
    drawing_access_init(ACCESS.get().secure);
}

#[no_mangle]
pub extern "C" fn drawing_access_view() -> u8 {
    let state = ACCESS.get();
    if !state.secure {
        0
    } else if !state.token {
        1
    } else {
        2
    }
}
fn field(index: u8) -> &'static str {
    let state = ACCESS.get();
    match index {
        0 => include_str!("drawing_access.html"),
        1 if state.visible => "text",
        1 => "password",
        2 if state.visible => "隐藏",
        2 => "显示",
        3 => match state.notice {
            1 => "仅用于画线，请保存在 OpenClaw 的秘密配置中。",
            3 => "Token 已复制",
            4 => "请选中输入框手动复制",
            _ => "",
        },
        4 => "/api/trade/drawing-token",
        5 => "请先登录安全看盘入口",
        6 => "/chart?settings=cache",
        _ => "",
    }
}
#[no_mangle]
pub extern "C" fn drawing_access_text(index: u8) -> *const u8 {
    field(index).as_ptr()
}
#[no_mangle]
pub extern "C" fn drawing_access_length(index: u8) -> usize {
    field(index).len()
}
