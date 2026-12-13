//! Per-mounted operator AI settings form. The password stays in its DOM input.
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
struct Panel {
    secure: bool,
    loaded: bool,
    mode: u8,
    has_token: bool,
    busy: bool,
    needs_login: bool,
    notice: u8,
}

thread_local! {static PANEL:Cell<Panel>=Cell::default();}
fn edit(f: impl FnOnce(&mut Panel)) {
    PANEL.with(|p| {
        let mut v = p.get();
        f(&mut v);
        p.set(v);
    });
}

#[no_mangle]
pub extern "C" fn agent_panel_open(https: bool, chart: bool) -> bool {
    PANEL.set(Panel {
        secure: https && chart,
        ..Default::default()
    });
    PANEL.get().secure
}
#[no_mangle]
pub extern "C" fn agent_panel_loaded(mode: u8, has_token: bool, saved: bool) {
    edit(|p| {
        p.loaded = true;
        p.mode = mode;
        p.has_token = has_token;
        p.busy = false;
        p.notice = if saved { 1 } else { 0 };
    });
}
#[no_mangle]
pub extern "C" fn agent_panel_edit(mode: u8) {
    edit(|p| {
        p.mode = mode;
        p.notice = 0;
    });
}
#[no_mangle]
pub extern "C" fn agent_panel_save() -> bool {
    let p = PANEL.get();
    if !p.loaded || p.busy {
        return false;
    }
    edit(|p| {
        p.busy = true;
        p.notice = 0;
    });
    true
}
#[no_mangle]
pub extern "C" fn agent_panel_failure(stage: u8, status: u16, network: bool, detail: bool) {
    edit(|p| {
        p.busy = false;
        p.notice = match (stage, status, network, detail) {
            (0 | 1, 401, false, _) => {
                p.needs_login = true;
                2
            }
            (0, _, true, _) => 3,
            (0, 0, false, _) => 7,
            (0, _, false, _) => 4,
            (_, _, true, _) => 5,
            (2, 1.., false, _) => 6,
            (1, 1.., false, false) => 8,
            _ => 7,
        }
    });
}
#[no_mangle]
pub extern "C" fn agent_panel_view() -> u32 {
    let p = PANEL.get();
    let mut mask = 0u32;
    for (i, show) in [
        !p.secure,
        p.secure && p.loaded,
        p.secure && !p.loaded && p.notice == 0,
        p.notice != 0,
        p.needs_login,
        p.secure && !p.loaded && p.notice != 0 && !p.needs_login,
        p.mode >= 2,
        p.busy || p.needs_login,
        p.has_token,
        p.busy,
        p.mode == 0,
    ]
    .iter()
    .enumerate()
    {
        if *show {
            mask |= 1 << i;
        }
    }
    mask
}
#[no_mangle]
pub extern "C" fn agent_panel_mode() -> u8 {
    PANEL.get().mode
}
#[no_mangle]
pub extern "C" fn agent_panel_notice() -> u8 {
    PANEL.get().notice
}
fn text(index: u8) -> &'static str {
    match index {
        0 => include_str!("agent_panel.html"),
        1 => "已保存，下一次调用将使用这份配置。",
        2 => "登录已过期，请重新登录后继续配置。",
        3 => "无法连接当前 NAS 的设置接口，请重新读取。",
        4 => "读取 AI 助手配置失败（",
        5 => "未收到服务器确认，请重新打开设置核对保存结果。",
        6 => "配置已提交，重新读取失败，请刷新核对。",
        8 => "保存设置失败",
        9 => "已配置 · 原地址留空可沿用",
        10 => "输入网关凭证",
        11 => "正在保存…",
        12 => "保存配置",
        13 => "使用 NAS 服务端配置的 Agent。未配置时，交易计划使用本地规则。",
        14 => "所有接入功能均停止调用外部 Agent，交易计划可继续使用本地规则。",
        15 => "/api/trade/agent-settings",
        16 => include_str!("../../trading/src/ai_channels.json"),
        _ => "",
    }
}
#[no_mangle]
pub extern "C" fn agent_panel_text(index: u8) -> *const u8 {
    text(index).as_ptr()
}
#[no_mangle]
pub extern "C" fn agent_panel_len(index: u8) -> usize {
    text(index).len()
}
