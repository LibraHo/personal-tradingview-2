//! Operator API page. Browser I/O (DOM, fetch, clipboard, locale dates) stays in the host.
use crate::js_text::{case_units, trimmed};
use std::cell::RefCell;

const HEADER: &str = "<h2>API 管理</h2><p>在「设置 → AI 助手」连接 Agent，平台即可调用它分析盘面和填写交易计划。外部 Agent 也能使用这里的授权 API 读取行情、执行扫描、写入复盘或管理画线。</p>";
const PUBLIC: &str = "<p>凭证管理需要安全登录。<a>打开 HTTPS API 管理</a></p>";
const SECURE: &str = include_str!("api_management.html");
const SCOPES: [(&str, &str); 5] = [
    ("read", "只读：行情、关注列表、扫描结果与事件"),
    ("manage", "管理：保存方案、执行扫描、启停监控"),
    ("review:read", "复盘读取：复盘、计划、成交、持仓与导出"),
    ("review:write", "复盘写入：复盘、计划、成交、持仓与同步"),
    ("tokens", "凭证管理：创建和撤销其他 API 凭证"),
];

#[derive(Default)]
struct Page {
    routes: Vec<(usize, Vec<u16>)>,
    categories: Vec<Vec<u16>>,
    visible: Vec<u32>,
    input: Vec<u16>,
    output: String,
    scopes: Vec<usize>,
    name_valid: bool,
    query: Vec<u16>,
    category: Vec<u16>,
    revoke_id: Vec<u16>,
    authorized: bool,
    busy: bool,
}
thread_local! { static PAGE: RefCell<Page> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn catalog_init(https: bool, chart: bool, trade: bool) -> bool {
    let secure = https && (chart || trade);
    PAGE.with_borrow_mut(|p| {
        *p = Page {
            scopes: vec![0],
            name_valid: true,
            ..Default::default()
        };
        p.output = format!(
            "{HEADER}{}<p role=\"status\"></p>",
            if secure { SECURE } else { PUBLIC }
        );
    });
    secure
}
#[no_mangle]
pub extern "C" fn catalog_input(len: usize) -> *mut u16 {
    PAGE.with_borrow_mut(|p| {
        p.input.resize(len, 0);
        p.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn catalog_output() -> *const u8 {
    PAGE.with_borrow(|p| p.output.as_ptr())
}
#[no_mangle]
pub extern "C" fn catalog_length() -> usize {
    PAGE.with_borrow(|p| p.output.len())
}
#[no_mangle]
pub extern "C" fn catalog_field(field: u8) {
    PAGE.with_borrow_mut(|p| match field {
        0 => p.name_valid = !trimmed(&p.input).is_empty(),
        1 => p.query = case_units(&p.input, false),
        2 => p.category.clone_from(&p.input),
        3 => p.revoke_id.clone_from(&p.input),
        _ => (),
    });
}
#[no_mangle]
pub extern "C" fn catalog_scope(index: usize, enabled: bool) {
    PAGE.with_borrow_mut(|p| {
        if index >= SCOPES.len() {
            return;
        }
        p.scopes.retain(|v| *v != index);
        if enabled {
            p.scopes.push(index);
        }
    });
}
#[no_mangle]
pub extern "C" fn catalog_scope_count() -> usize {
    SCOPES.len()
}
#[no_mangle]
pub extern "C" fn catalog_scope_text(index: usize, label: bool) {
    PAGE.with_borrow_mut(|p| {
        p.output = if label {
            SCOPES[index].1
        } else {
            SCOPES[index].0
        }
        .into()
    });
}
#[no_mangle]
pub extern "C" fn catalog_selected() {
    PAGE.with_borrow_mut(|p| {
        p.output = p
            .scopes
            .iter()
            .map(|i| SCOPES[*i].0)
            .collect::<Vec<_>>()
            .join(",")
    });
}
#[no_mangle]
pub extern "C" fn catalog_authorize(csrf: bool) {
    PAGE.with_borrow_mut(|p| p.authorized = csrf);
}
#[no_mangle]
pub extern "C" fn catalog_busy(busy: bool) {
    PAGE.with_borrow_mut(|p| p.busy = busy);
}
#[no_mangle]
pub extern "C" fn catalog_disabled(control: u8) -> bool {
    PAGE.with_borrow(|p| match control {
        0 => p.busy || !p.authorized,
        1 => !p.name_valid || p.scopes.is_empty(),
        _ => p.busy,
    })
}
#[no_mangle]
pub extern "C" fn catalog_token_state(revoked: bool) -> u8 {
    PAGE.with_borrow(|p| {
        if revoked {
            2
        } else if p.input == p.revoke_id {
            1
        } else {
            0
        }
    })
}
#[no_mangle]
pub extern "C" fn catalog_reset_routes() {
    PAGE.with_borrow_mut(|p| {
        p.routes.clear();
        p.categories.clear();
        p.visible.clear()
    });
}
#[no_mangle]
pub extern "C" fn catalog_add_category() -> usize {
    PAGE.with_borrow_mut(|p| {
        if let Some(index) = p.categories.iter().position(|c| c == &p.input) {
            return index;
        }
        let index = p.categories.len();
        p.categories.push(p.input.clone());
        index
    })
}
#[no_mangle]
pub extern "C" fn catalog_index_route(category: usize) {
    PAGE.with_borrow_mut(|p| {
        let key = case_units(&p.input, false);
        p.routes.push((category, key))
    });
}
#[no_mangle]
pub extern "C" fn catalog_filter() -> usize {
    PAGE.with_borrow_mut(|p| {
        p.visible.clear();
        for (i, (category, key)) in p.routes.iter().enumerate() {
            if (p.category.is_empty() || p.categories[*category] == p.category)
                && (p.query.is_empty() || key.windows(p.query.len()).any(|s| s == p.query))
            {
                p.visible.push(i as u32);
            }
        }
        p.visible.len()
    })
}
#[no_mangle]
pub extern "C" fn catalog_visible() -> *const u32 {
    PAGE.with_borrow(|p| p.visible.as_ptr())
}
#[no_mangle]
pub extern "C" fn catalog_text(key: u8) {
    PAGE.with_borrow_mut(|p| p.output = match key {
        0 => "请求失败",
        1 => "请从安全看盘入口登录后管理 API",
        2 => "新凭证仅在此显示一次，请保存到客户端秘密配置。",
        3 => "已复制新凭证",
        4 => "凭证已撤销",
        5 => "参数、请求体和响应定义如下；$ref 对应下方模型定义或下载文件中的 components。",
        6 => "HTTPS 服务",
        7 => "行情服务",
        8 => " 个接口",
        9 => "已撤销",
        10 => "<button data-action=\"revoke\">撤销</button>",
        11 => "<span>撤销后该客户端立即失去访问权限。</span><button data-action=\"confirm\">确认撤销</button><button data-action=\"cancel\">取消</button>",
        _ => "",
    }.into());
}
