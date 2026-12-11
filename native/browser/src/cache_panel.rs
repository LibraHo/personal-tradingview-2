//! Cache settings view. The DOM host supplies Intl-formatted numbers and dates.
use std::cell::RefCell;
use std::fmt::Write;

#[derive(Default)]
struct Panel {
    fields: [String; 6],
    input: Vec<u8>,
    html: String,
    ticket: u32,
    has_data: bool,
    error: String,
}
thread_local! { static PANEL: RefCell<Panel> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn cache_input(len: usize) -> *mut u8 {
    PANEL.with_borrow_mut(|p| {
        p.input.resize(len, 0);
        p.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn cache_field(index: usize) {
    PANEL.with_borrow_mut(|p| {
        let input = std::str::from_utf8(&p.input).unwrap();
        p.fields[index].clear();
        for c in input.chars() {
            match c {
                '&' => p.fields[index].push_str("&amp;"),
                '<' => p.fields[index].push_str("&lt;"),
                '>' => p.fields[index].push_str("&gt;"),
                _ => p.fields[index].push(c),
            }
        }
    });
}

#[no_mangle]
pub extern "C" fn cache_request() -> u32 {
    PANEL.with_borrow_mut(|p| {
        p.ticket = p.ticket.wrapping_add(1);
        p.ticket
    })
}
#[no_mangle]
pub extern "C" fn cache_accept(ticket: u32) -> bool {
    PANEL.with_borrow(|p| p.ticket == ticket)
}
#[no_mangle]
pub extern "C" fn cache_result(success: bool, has_data: bool) {
    PANEL.with_borrow_mut(|p| {
        if success {
            p.has_data = has_data;
        } else {
            p.error.clone_from(&p.fields[0]);
        }
    })
}
#[no_mangle]
pub extern "C" fn cache_show_data() -> bool {
    PANEL.with_borrow(|p| p.has_data && p.error.is_empty())
}

#[no_mangle]
pub extern "C" fn cache_shell(embedded: bool) {
    PANEL.with_borrow_mut(|p| {
        p.html.clear();
        let attrs=if embedded {""} else {" role=\"dialog\" aria-modal=\"true\""};
        let close=if embedded {""} else {"<button aria-label=\"关闭缓存信息\">关闭</button>"};
        write!(p.html,"<div class=\"cache-dialog\" aria-labelledby=\"cache-title\"{attrs}><div class=\"cache-title\"><h2 id=\"cache-title\">数据与缓存</h2>{close}</div><p>行情保存在 NAS 的 SQLite 数据库，不依赖公司电脑的浏览器缓存。关闭网页或重启 NAS 后仍然保留。</p><section class=\"drawing-api-access\"></section></div>").unwrap();
    });
}
#[no_mangle]
pub extern "C" fn cache_pending() {
    PANEL.with_borrow_mut(|p| {
        p.html = if p.error.is_empty() {
            "<p role=\"status\">正在读取 NAS 缓存…</p>".into()
        } else {
            format!("<div role=\"alert\">{}</div>", p.error)
        };
    });
}
#[no_mangle]
pub extern "C" fn cache_summary() {
    PANEL.with_borrow_mut(|p| {
        let [total,mib,intraday,daily,long,symbol]=&p.fields;
        p.html=format!("<div class=\"cache-summary\"><div><strong>{total}</strong><span>已保存 K 线</span></div><div><strong>{mib} MiB</strong><span>数据库及写入日志</span></div><div><strong>{intraday} 天 / {daily} 天</strong><span>日内 / 日线保留范围</span></div></div><p>周线 / 月线保留 {long} 天；实际起始日期受上市时间与行情权限限制。</p><h3>{symbol} · 已有数据</h3><div class=\"cache-table\"><table class=\"market-table cache-series\"><thead><tr><th>周期</th><th>时段</th><th>根数</th><th>最早</th><th>最新</th></tr></thead><tbody>");
    });
}

#[no_mangle]
pub extern "C" fn cache_row() {
    PANEL.with_borrow_mut(|p| {
        let [period,mode,count,oldest,newest,_]=&p.fields;
        let label=match period.as_str() {"120m"=>"2小时","240m"=>"4小时","1d"=>"日线","1w"=>"周线","1mo"=>"月线",other=>other};
        let session=match mode.as_str() {"all"=>"全时段","extended"=>"盘前盘后及盘中","regular"=>"常规",other=>other};
        write!(p.html,"<tr><td>{label}</td><td>{session}</td><td>{count}</td><td>{oldest}</td><td>{newest}</td></tr>").unwrap();
    });
}
#[no_mangle]
pub extern "C" fn cache_end(empty: bool) {
    PANEL.with_borrow_mut(|p| {
        p.html.push_str("</tbody></table>");
        if empty {p.html.push_str("<p>该股票还没有本地 K 线，需要行情权限才能首次下载。</p>");}
        p.html.push_str("</div><p class=\"cache-explanation\">再次打开优先复用已有 K 线，按最新缓存日期补齐缺口，并重读少量近期数据校正未结束 K 线。拖动到更早日期时先查本地，再请求缺少的历史。</p><p class=\"cache-explanation\">盘口深度是短期内存快照，不写入历史数据库。图表、指标模板与盘口参数保存在 NAS；实时行情权限失效时，缓存可以继续看，但不会变成实时数据。</p>");
    });
}
#[no_mangle]
pub extern "C" fn cache_keyboard(
    embedded: bool,
    escape: bool,
    tab: bool,
    shift: bool,
    first: bool,
    last: bool,
) -> u8 {
    if embedded {
        0
    } else if escape {
        1
    } else if tab && shift && first {
        2
    } else if tab && !shift && last {
        3
    } else {
        0
    }
}
#[no_mangle]
pub extern "C" fn cache_html() -> *const u8 {
    PANEL.with_borrow(|p| p.html.as_ptr())
}
#[no_mangle]
pub extern "C" fn cache_html_len() -> usize {
    PANEL.with_borrow(|p| p.html.len())
}
