//! Market breadth, limit ladders and yesterday's cohorts in the browser.
use crate::limit_board::escape;
use serde_json::Value;
use std::{cell::RefCell, fmt::Write};

#[link(wasm_import_module = "browser")]
extern "C" {
    fn number_text(number: f64, digits: i32, output: *mut u8, capacity: usize) -> usize;
}
pub(super) fn number(n: f64, digits: i32) -> String {
    let mut bytes = [0_u8; 64]; // The longest finite ECMAScript decimal with these precisions fits.
    let size = unsafe { number_text(n, digits, bytes.as_mut_ptr(), bytes.len()) };
    String::from_utf8_lossy(&bytes[..size]).into_owned()
}
pub(super) fn text(v: &Value) -> String {
    match v {
        Value::String(s) => escape(s),
        Value::Number(n) => number(n.as_f64().unwrap(), -1),
        _ => String::new(),
    }
}
fn fallback(v: &Value, default: &str) -> String {
    if v.is_null() {
        default.into()
    } else {
        text(v)
    }
}
fn or(a: &Value, b: &Value) -> String {
    if a.as_str().is_some_and(|s| !s.is_empty()) {
        text(a)
    } else {
        text(b)
    }
}
fn ratio(v: &Value) -> String {
    v.as_f64()
        .map_or_else(|| "—".into(), |n| number(n * 100., 1) + "%")
}
fn fixed(v: &Value) -> String {
    v.as_f64().map_or_else(|| "—".into(), |n| number(n, 2))
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn cards(out: &mut String, data: [(&str, String); 5]) {
    out.push_str("<div class='emotion-cards'>");
    for (k, v) in data {
        write!(
            out,
            "<article><span>{k}</span><strong>{v}</strong></article>"
        )
        .unwrap();
    }
    out.push_str("</div>");
}
fn warning(out: &mut String, v: &Value) {
    if let Some(s) = v.as_str().filter(|s| !s.is_empty()) {
        write!(out, "<p class='radar-warning'>{}</p>", escape(s)).unwrap();
    }
}

fn china(out: &mut String, r: &Value) {
    let pools = rows(&r["pools"]);
    let count = |key: &str| {
        pools
            .iter()
            .find(|p| p[0] == key)
            .map_or_else(|| "—".into(), |p| fallback(&p[1]["count"], "—"))
    };
    cards(
        out,
        [
            ("涨停池", count("up")),
            ("跌停池", count("down")),
            ("炸板", fallback(&r["broken_count"], "—")),
            ("炸板率", ratio(&r["broken_rate"])),
            ("最高连板", fallback(&r["max_streak"], "—")),
        ],
    );
    for pair in pools {
        let v = &pair[1];
        write!(
            out,
            "<p>{} · {} · {} · 覆盖 {}{}</p>",
            text(&pair[0]),
            or(&v["error"], &v["source"]),
            text(&v["trade_date"]),
            ratio(&v["coverage"]),
            if v["stale"] == true {
                " · 缓存过期"
            } else {
                ""
            }
        )
        .unwrap();
    }
    for item in rows(&r["warnings"]) {
        warning(out, item);
    }
    warning(out, &r["promotion_error"]);
    for (i, l) in rows(&r["levels"]).iter().enumerate() {
        write!(
            out,
            "<div><h4>{} 连板 · {} 只</h4><div class='radar-member-list'>",
            text(&l["level"]),
            text(&l["count"])
        )
        .unwrap();
        for (j, s) in rows(&l["stocks"]).iter().enumerate() {
            write!(
                out,
                "<button data-level='{i}' data-stock='{j}'>{} {}</button>",
                text(&s["name"]),
                text(&s["symbol"])
            )
            .unwrap();
        }
        out.push_str("</div></div>");
    }
    write!(
        out,
        "<h4>连板晋级（{} → {}）</h4>",
        text(&r["previous_trade_date"]),
        text(&r["trade_date"])
    )
    .unwrap();
    for p in rows(&r["promotion"]) {
        write!(
            out,
            "<p>{} → {} 板：{}/{}，{}</p>",
            text(&p["from"]),
            text(&p["to"]),
            text(&p["success"]),
            text(&p["denominator"]),
            ratio(&p["rate"])
        )
        .unwrap();
    }
    out.push_str("<h4>昨日涨停 / 强势股今日反馈</h4>");
    for pair in rows(&r["feedback"]) {
        let v = &pair[1];
        let label = if pair[0] == "previous" {
            "昨日涨停"
        } else {
            "昨日强势"
        };
        let detail = if v["error"].as_str().is_some_and(|s| !s.is_empty()) {
            text(&v["error"])
        } else {
            format!(
                "平均涨跌 {}% · 上涨占比 {} · 分母 {}/{} · 覆盖 {}",
                fixed(&v["average_change"]),
                ratio(&v["up_ratio"]),
                fallback(&v["denominator"], "undefined"),
                fallback(&v["expected"], "undefined"),
                ratio(&v["coverage"])
            )
        };
        write!(
            out,
            "<p>{label}：{detail}<small>{}</small></p>",
            text(&v["definition"])
        )
        .unwrap();
    }
}
fn us(out: &mut String, r: &Value) {
    write!(
        out,
        "<p>样本有效 {}/{} · 覆盖 {} · 数据失败 {}</p>",
        text(&r["denominator"]),
        text(&r["expected"]),
        ratio(&r["coverage"]),
        rows(&r["failures"]).len()
    )
    .unwrap();
    cards(
        out,
        [
            ("站上 MA20", ratio(&r["above_ma20_ratio"])),
            ("站上 MA50", ratio(&r["above_ma50_ratio"])),
            ("252日收盘新高", text(&r["new_high"])),
            ("252日收盘新低", text(&r["new_low"])),
            ("上涨占比", ratio(&r["up_ratio"])),
        ],
    );
    let diffusion = &r["industry_diffusion"];
    write!(
        out,
        "<p>新高/新低有效分母 {} · 行业上涨 {}/{}</p><div class='radar-member-list'>",
        text(&r["high_low_denominator"]),
        text(&diffusion["up"]),
        text(&diffusion["denominator"])
    )
    .unwrap();
    for (i, p) in rows(&r["proxies"]).iter().enumerate() {
        let value = if p["error"].as_str().is_some_and(|s| !s.is_empty()) {
            text(&p["error"])
        } else {
            fixed(&p["change"]) + "%"
        };
        write!(
            out,
            "<button data-stock='{i}'>{} · {value}</button>",
            text(&p["name"])
        )
        .unwrap();
    }
    out.push_str("</div><details><summary>样本与失败明细</summary>");
    for row in rows(&r["rows"]) {
        write!(
            out,
            "<p>{} · {}%</p>",
            text(&row["symbol"]),
            fixed(&row["change"])
        )
        .unwrap();
    }
    for row in rows(&r["failures"]) {
        write!(
            out,
            "<p>{}：{}</p>",
            text(&row["symbol"]),
            text(&row["error"])
        )
        .unwrap();
    }
    out.push_str("</details>");
}
#[derive(Default)]
struct Panel {
    cn: bool,
    ticket: u32,
    running: bool,
    input: Vec<u8>,
    alerts: String,
    data: String,
    title: String,
    error: String,
    html: String,
}
thread_local! {static PANEL:RefCell<Panel>=RefCell::default();}
#[no_mangle]
pub extern "C" fn analytics_begin(cn: bool) -> u32 {
    PANEL.with_borrow_mut(|p| {
        p.cn = cn;
        p.ticket = p.ticket.wrapping_add(1);
        p.running = false;
        p.data.clear();
        p.alerts.clear();
        p.error.clear();
        p.title = if cn {
            "涨停梯队 · 晋级 · 昨日反馈"
        } else {
            "自选样本宽度 · 行业扩散"
        }
        .into();
        p.ticket
    })
}
#[no_mangle]
pub extern "C" fn analytics_input(n: usize) -> *mut u8 {
    PANEL.with_borrow_mut(|p| {
        p.input.resize(n, 0);
        p.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn analytics_reply(ticket: u32, success: bool) -> i32 {
    PANEL.with_borrow_mut(|p| {
        if ticket != p.ticket {
            return -1;
        }
        if !success {
            p.error = escape(&String::from_utf8_lossy(&p.input));
            return 0;
        }
        let Ok(data) = serde_json::from_slice::<Value>(&p.input) else {
            return -1;
        };
        p.running = data["status"] == "running";
        p.alerts.clear();
        p.data.clear();
        if p.running {
            write!(
                p.alerts,
                "<p role='status'>后台统计 {}/{}，关闭页面仍继续。</p>",
                text(&data["done"]),
                text(&data["total"])
            )
            .unwrap();
        }
        if data["error"].as_str().is_some_and(|s| !s.is_empty()) {
            write!(p.alerts, "<p role='alert'>{}</p>", text(&data["error"])).unwrap();
        }
        let r = &data["result"];
        if r.is_object() {
            let source = text(&r["source"]);
            let day = text(&r["trade_date"]);
            write!(
                p.data,
                "<p>{}{} · 交易日 {} · 抓取 {}</p><p>{}</p>",
                text(&r["scope"]),
                if source.is_empty() {
                    source
                } else {
                    format!(" · {source}")
                },
                if day.is_empty() { "未知" } else { &day },
                text(&data["updatedText"]),
                or(&r["definition"], &r["coverage_note"])
            )
            .unwrap();
            if p.cn {
                china(&mut p.data, r)
            } else {
                us(&mut p.data, r)
            }
        }
        if p.running {
            2500
        } else {
            0
        }
    })
}
#[no_mangle]
pub extern "C" fn analytics_running() -> bool {
    PANEL.with_borrow(|p| p.running)
}
#[no_mangle]
pub extern "C" fn analytics_render(part: u32) -> *const u8 {
    PANEL.with_borrow_mut(|p|{
        p.html=match part{
            0=>format!("<h3>{}</h3><button data-refresh>刷新扩展统计</button><div data-alerts style='display:contents'></div><div data-result style='display:contents'></div>",p.title),
            1=>if p.error.is_empty(){p.alerts.clone()}else{format!("<p role='alert'>{}</p>{}",p.error,p.alerts)},
            _=>p.data.clone()
        };p.html.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn analytics_size() -> usize {
    PANEL.with_borrow(|p| p.html.len())
}

#[derive(Default)]
struct Emotion {
    ticket: u32,
    input: Vec<u8>,
    market: String,
    heading: String,
    body: String,
}
thread_local! {static EMOTION:RefCell<Emotion>=RefCell::default();}
#[no_mangle]
pub extern "C" fn emotion_input(n: usize) -> *mut u8 {
    EMOTION.with_borrow_mut(|s| {
        s.input.resize(n, 0);
        s.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn emotion_begin(cn: bool) -> u32 {
    EMOTION.with_borrow_mut(|s| {
        s.ticket = s.ticket.wrapping_add(1);
        s.market = if cn { "CN" } else { "US" }.into();
        s.body = "<p role='status'>正在读取市场情绪…</p>".into();
        s.ticket
    })
}
#[no_mangle]
pub extern "C" fn emotion_label(selected: bool) {
    EMOTION.with_borrow_mut(|s| {
        let label = String::from_utf8_lossy(&s.input);
        s.heading = format!(
            "<h3>{}涨跌分布</h3>{}",
            if label.is_empty() {
                "全市场".into()
            } else {
                escape(&label)
            },
            if selected {
                "<button>返回全市场</button>"
            } else {
                ""
            }
        );
    });
}
fn emotion_body(data: &Value, market: &str) -> String {
    let mut out = String::new();
    if data["stale"] == true {
        write!(
            out,
            "<p class='radar-warning'>正在显示缓存 · {}</p>",
            text(&data["error"])
        )
        .unwrap();
    }
    out.push_str("<div class='emotion-cards'>");
    let mut metrics = vec![
        ("上涨家数", text(&data["up"])),
        ("下跌家数", text(&data["down"])),
        ("平盘家数", text(&data["flat"])),
        (
            "上涨占比",
            data["up_ratio"]
                .as_f64()
                .map_or_else(|| "—".into(), |v| number(v, 1) + "%"),
        ),
        ("涨跌家数差", text(&data["net_advances"])),
    ];
    if market == "CN" {
        metrics.extend([
            ("涨停", fallback(&data["limit_up"], "—")),
            ("跌停", fallback(&data["limit_down"], "—")),
        ]);
    }
    for (key, value) in metrics {
        write!(
            out,
            "<article><span>{key}</span><strong>{value}</strong></article>"
        )
        .unwrap();
    }
    out.push_str("</div><div class='emotion-distribution' aria-label='涨跌分布图'>");
    let bins = rows(&data["bins"]);
    let max = bins
        .iter()
        .filter_map(|b| b["count"].as_f64())
        .fold(1_f64, f64::max);
    for bin in bins {
        let width = (bin["count"].as_f64().unwrap_or(0.) / max * 100.).max(0.);
        write!(out,"<div class='emotion-bin'><span>{}</span><div><i class='bin-{}' style='width:{}%'></i></div><b>{}</b></div>",text(&bin["label"]),text(&bin["side"]),number(width,-1),text(&bin["count"])).unwrap();
    }
    let source = or(&data["source"], &data["provider"]);
    let scope = text(&data["scope"]);
    write!(out,"</div><p class='radar-meta'>{} · 范围 {} · 抓取 {}。上涨占比按可分类区间计算；涨跌停按数据源单列，未重复加进区间总数。{} {}</p>",
        if source.is_empty(){"涨跌分布"}else{&source},if scope.is_empty(){market}else{&scope},text(&data["updatedText"]),text(&data["coverage_note"]),text(&data["time_note"])).unwrap();
    out
}
#[no_mangle]
pub extern "C" fn emotion_reply(ticket: u32, success: bool) -> bool {
    EMOTION.with_borrow_mut(|s| {
        if ticket != s.ticket {
            return false;
        }
        s.body = if success {
            let Ok(data) = serde_json::from_slice::<Value>(&s.input) else {
                return false;
            };
            emotion_body(&data, &s.market)
        } else {
            let error = String::from_utf8_lossy(&s.input);
            if error.is_empty() {
                "<p role='status'>正在读取市场情绪…</p>".into()
            } else {
                format!("<p class='radar-error' role='alert'>{}</p>", escape(&error))
            }
        };
        true
    })
}
#[no_mangle]
pub extern "C" fn emotion_ptr(heading: bool) -> *const u8 {
    EMOTION.with_borrow(|s| {
        if heading {
            s.heading.as_ptr()
        } else {
            s.body.as_ptr()
        }
    })
}
#[no_mangle]
pub extern "C" fn emotion_size(heading: bool) -> usize {
    EMOTION.with_borrow(|s| {
        if heading {
            s.heading.len()
        } else {
            s.body.len()
        }
    })
}
