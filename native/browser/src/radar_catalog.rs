//! Progressive board catalog, heat map paging and ETF rankings.
use crate::analytics_view::{number, text};
use crate::limit_board::escape;
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    cmp::Ordering,
    collections::{HashMap, HashSet},
    fmt::Write,
};

#[link(wasm_import_module = "browser")]
extern "C" {
    fn compare_zh(a: *const u8, alen: usize, b: *const u8, blen: usize) -> i32;
}
const KINDS: [(&str, &str); 4] = [
    ("industry", "行业板块"),
    ("concept", "概念题材"),
    ("theme", "主题板块"),
    ("etf", "11 行业 ETF"),
];
const SORTS: [(&str, &str); 4] = [
    ("change", "涨幅优先"),
    ("changeAsc", "跌幅优先"),
    ("turnover", "成交额优先"),
    ("name", "名称"),
];
fn string<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}
fn first<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.is_empty() {
        b
    } else {
        a
    }
}
#[derive(Default)]
struct Catalog {
    cn: bool,
    kind: usize,
    query: String,
    sort: usize,
    ticket: u32,
    phase: u32,
    page: String,
    seen: HashSet<String>,
    items: Vec<Value>,
    order: Vec<usize>,
    picked: Vec<String>,
    favorite: HashSet<String>,
    sources: Vec<String>,
    updated: String,
    error: String,
    notice: String,
    input: Vec<u8>,
    output: String,
}
impl Catalog {
    fn order_rows(&mut self) {
        let term = self.query.to_lowercase();
        let mut indices: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                term.is_empty()
                    || format!("{} {}", string(r, "name"), string(r, "symbol"))
                        .to_lowercase()
                        .contains(&term)
            })
            .map(|(i, _)| i)
            .collect();
        indices.sort_by(|&a, &b| {
            let a = &self.items[a];
            let b = &self.items[b];
            if self.sort == 3 {
                let a = string(a, "name");
                let b = string(b, "name");
                return unsafe { compare_zh(a.as_ptr(), a.len(), b.as_ptr(), b.len()) }.cmp(&0);
            }
            let key = if self.sort == 2 { "turnover" } else { "change" };
            match (a[key].as_f64(), b[key].as_f64()) {
                (Some(a), Some(b)) => if self.sort == 1 {
                    a.partial_cmp(&b)
                } else {
                    b.partial_cmp(&a)
                }
                .unwrap_or(Ordering::Equal),
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                _ => Ordering::Equal,
            }
        });
        self.order = indices;
    }

    fn request(&self) -> Value {
        let market = if self.cn { "CN" } else { "US" };
        let kind = KINDS[self.kind].0;
        match self.phase {
            1 => json!(["radar/catalog", [["market", market], ["kind", kind]]]),
            2 => json!([
                "radar/heatmap",
                [["market", market], ["kind", kind], ["page", self.page]]
            ]),
            3 => {
                json!(["quotes",{"symbols":self.items.iter().map(|r|string(r,"symbol")).collect::<Vec<_>>().join(",")}])
            }
            _ => Value::Null,
        }
    }
    fn source(&mut self, prefix: &str, name: &str) {
        if !name.is_empty() {
            let label = format!("{prefix} {name}");
            if !self.sources.contains(&label) {
                self.sources.push(label);
            }
        }
    }
    fn page(&mut self, snapshot: &Value) {
        let data = &snapshot["data"];
        self.updated = string(snapshot, "updated").into();
        let stale = data["stale"] == true;
        let failure = first(string(data, "error"), "上游暂不可用");
        let provider = first(string(data, "source"), string(data, "provider"));
        match self.phase {
            1 => {
                self.source("目录", provider);
                self.items = data["rows"].as_array().cloned().unwrap_or_default();
                if stale {
                    self.notice = format!("目录为缓存：{failure}");
                }
                self.phase = if self.kind == 3 { 3 } else { 2 };
            }
            2 => {
                self.source("热力图", provider);
                // Map replacement keeps the first appearance of a symbol in the original ordering.
                let mut positions: HashMap<String, usize> = HashMap::new();
                let mut merged = Vec::new();
                for row in self.items.drain(..) {
                    let symbol = string(&row, "symbol").to_owned();
                    let i = *positions.entry(symbol).or_insert(merged.len());
                    if i < merged.len() {
                        merged[i] = row;
                    } else {
                        merged.push(row);
                    }
                }
                for row in data["rows"].as_array().into_iter().flatten() {
                    let symbol = string(row, "symbol").to_owned();
                    let i = *positions.entry(symbol).or_insert(merged.len());
                    if i == merged.len() {
                        merged.push(json!({}));
                    }
                    if let (Some(target), Some(fields)) =
                        (merged[i].as_object_mut(), row.as_object())
                    {
                        target.extend(fields.clone());
                        target.insert("instrument".into(), json!("板块指数"));
                    }
                }
                self.items = merged;
                if stale {
                    self.notice = format!("热力图为缓存：{failure}");
                }
                self.page = string(data, "next_page").into();
                if self.page.is_empty() {
                    self.phase = 0;
                } else if !self.seen.insert(self.page.clone()) {
                    self.error = "数据源重复返回分页游标，已保留收到的板块".into();
                    self.phase = 0;
                }
            }
            3 => {
                let quotes = data["quotes"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                self.source(
                    "报价",
                    first(
                        string(data, "provider"),
                        quotes.first().map_or("", |v| string(v, "provider")),
                    ),
                );
                let lookup: HashMap<_, _> =
                    quotes.iter().map(|r| (string(r, "symbol"), r)).collect();
                for row in &mut self.items {
                    let change = lookup
                        .get(string(row, "symbol"))
                        .and_then(|r| r.get("change_percent"))
                        .cloned();
                    if let Some(fields) = row.as_object_mut() {
                        if let Some(v) = change {
                            fields.insert("change".into(), v);
                        } else {
                            fields.remove("change");
                        }
                    }
                }
                if stale {
                    self.notice = "ETF 行情为缓存".into();
                }
                self.phase = 0;
            }
            _ => {}
        }
    }

    fn shell(&self) -> String {
        let mut html = String::from("<div class='radar-toolbar'><label>分类<select data-kind>");
        for (i, (key, label)) in KINDS.iter().enumerate().take(if self.cn { 2 } else { 4 }) {
            write!(
                html,
                "<option value='{key}'{}>{label}</option>",
                if self.kind == i { " selected" } else { "" }
            )
            .unwrap();
        }
        write!(html,"</select></label><input aria-label='搜索板块' placeholder='搜索名称或代码' value='{}'><label>排序<select data-sort>",escape(&self.query)).unwrap();
        for (i, (key, label)) in SORTS.iter().enumerate() {
            write!(
                html,
                "<option value='{key}'{}>{label}</option>",
                if self.sort == i { " selected" } else { "" }
            )
            .unwrap();
        }
        html.push_str("</select></label></div><div class='radar-toolbar' data-summary></div><div data-notices style='display:contents'></div><p class='radar-meta'></p><div class='radar-table'><table class='market-table radar-stocks'><thead><tr>");
        for label in [
            "选择",
            "板块 / 题材",
            "涨跌幅",
            "成交额",
            "上涨 / 下跌 / 平盘",
            "领涨股",
            "操作",
        ] {
            write!(html, "<th>{label}</th>").unwrap();
        }
        html.push_str("</tr></thead><tbody></tbody></table></div><div data-empty style='display:contents'></div>");
        html
    }
    fn render(&self, part: u32) -> String {
        let mut html = String::new();
        match part {
            0 => return self.shell(),
            1 => {
                let n = self.order.len();
                let picked = self.picked.len();
                write!(html,"<span>{n} / {} 个{}</span><button data-all{}>全选当前结果</button><button data-clear{}>清空选择</button><button data-scan{}>扫描已选（{picked}）</button>",
                    self.items.len(),if self.phase>0{" · 加载中…"}else{""},if n==0{" disabled"}else{""},if picked==0{" disabled"}else{""},if picked==0{" disabled"}else{""}).unwrap();
            }
            2 => {
                if !self.error.is_empty() {
                    write!(
                        html,
                        "<p class='radar-error' role='alert'>{}</p>",
                        escape(&self.error)
                    )
                    .unwrap();
                }
                if !self.notice.is_empty() {
                    write!(
                        html,
                        "<p class='radar-warning'>{}</p>",
                        escape(&self.notice)
                    )
                    .unwrap();
                }
            }
            3 => {
                html = self.sources.join(" · ");
                if !self.updated.is_empty() {
                    write!(html, " · 抓取 {}", self.updated).unwrap();
                }
            }
            4 => {
                for &i in &self.order {
                    let item = &self.items[i];
                    let symbol = string(item, "symbol");
                    let name = text(&item["name"]);
                    let picked = self.picked.iter().any(|s| s == symbol);
                    let val = item["change"].as_f64();
                    let pct = val.map_or_else(
                        || "—".into(),
                        |n| format!("{}{}%", if n > 0. { "+" } else { "" }, number(n, 2)),
                    );
                    let amount = item["turnover"].as_f64().map_or_else(
                        || "—".into(),
                        |n| {
                            if n >= 1e8 {
                                number(n / 1e8, 2) + " 亿"
                            } else {
                                number(n / 1e4, 1) + " 万"
                            }
                        },
                    );
                    let count = |key: &str| {
                        if item[key].is_null() {
                            "—".into()
                        } else {
                            text(&item[key])
                        }
                    };
                    let leader = string(item, "leader");
                    write!(html,"<tr data-index='{i}'{}><td><input data-pick aria-label='选择 {name}' type='checkbox'{}></td><td><button data-open class='radar-name'>{name}</button><small>{}</small></td><td class='{}'>{pct}</td><td>{amount}</td><td>{} / {} / {}</td><td>",
                        if picked{" class='selected'"}else{""},if picked{" checked"}else{""},escape(symbol),if val.unwrap_or(0.)>=0.{"radar-up"}else{"radar-down"},
                        count("up"),count("down"),count("flat")).unwrap();
                    if leader.is_empty() {
                        html.push('—');
                    } else {
                        write!(html, "<button data-leader>{}</button>", escape(leader)).unwrap();
                    }
                    write!(html,"</td><td><div class='radar-actions'><button data-favorite aria-label='收藏 {name}'>{}</button>",if self.favorite.contains(symbol){"★ 已关注"}else{"☆ 关注"}).unwrap();
                    if self.kind != 3 {
                        html.push_str("<button data-members>成分股</button>");
                    }
                    html.push_str("<button data-single>扫描</button></div></td></tr>");
                }
            }
            5 if self.phase == 0 && self.items.is_empty() && self.error.is_empty() => {
                html.push_str("<p>数据源暂未提供这一分类的板块。</p>")
            }
            _ => {}
        }
        html
    }
}
thread_local! {static MODEL:RefCell<Catalog>=RefCell::default();}
#[no_mangle]
pub extern "C" fn rankings_input(n: usize) -> *mut u8 {
    MODEL.with_borrow_mut(|s| {
        s.input.resize(n, 0);
        s.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn rankings_begin(cn: bool, kind: i32) -> u32 {
    MODEL.with_borrow_mut(|s| {
        s.cn = cn;
        if (0..4).contains(&kind) {
            s.kind = kind as usize;
        }
        s.ticket = s.ticket.wrapping_add(1);
        s.phase = if s.kind == 2 { 2 } else { 1 };
        s.page.clear();
        s.seen.clear();
        s.items.clear();
        s.order.clear();
        s.picked.clear();
        s.error.clear();
        s.notice.clear();
        s.sources.clear();
        s.updated.clear();
        s.ticket
    })
}
#[no_mangle]
pub extern "C" fn rankings_reply(ticket: u32, success: bool) -> bool {
    MODEL.with_borrow_mut(|s| {
        if ticket != s.ticket {
            return false;
        }
        if success {
            let snapshot = serde_json::from_slice::<Value>(&s.input).unwrap_or_default();
            let key = if s.phase == 3 { "quotes" } else { "rows" };
            if !snapshot["data"][key].is_array() {
                s.error = "板块行情数据格式无效，请刷新重试".into();
                s.phase = 0;
                return true;
            }
            s.page(&snapshot);
            s.order_rows();
        } else {
            s.error = String::from_utf8_lossy(&s.input).into_owned();
            s.phase = 0;
        }
        true
    })
}
#[no_mangle]
pub extern "C" fn rankings_action(op: u32, index: usize) {
    MODEL.with_borrow_mut(|s| match op {
        0 => {
            s.query = String::from_utf8_lossy(&s.input).into_owned();
            s.order_rows();
        }
        1 if index < 4 => {
            s.sort = index;
            s.order_rows();
        }
        2 | 3 if index < s.items.len() => {
            let symbol = string(&s.items[index], "symbol");
            if op == 2 {
                s.picked.push(symbol.into());
            } else {
                s.picked.retain(|v| v != symbol);
            }
        }
        4 => {
            s.picked = s
                .order
                .iter()
                .map(|&i| string(&s.items[i], "symbol").into())
                .collect()
        }
        5 => s.picked.clear(),
        6 => s.favorite = serde_json::from_slice(&s.input).unwrap_or_default(),
        _ => {}
    })
}
#[no_mangle]
pub extern "C" fn rankings_output(part: u32, index: usize) -> *const u8 {
    MODEL.with_borrow_mut(|s| {
        s.output = match part {
            6 => s.request().to_string(),
            7 => s.items.get(index).unwrap_or(&Value::Null).to_string(),
            8 => {
                let items: Vec<_> = s
                    .items
                    .iter()
                    .filter(|r| s.picked.iter().any(|c| c == string(r, "symbol")))
                    .collect();
                json!([KINDS[s.kind].1, items]).to_string()
            }
            _ => s.render(part),
        };
        s.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn rankings_size() -> usize {
    MODEL.with_borrow(|s| s.output.len())
}

#[derive(Default)]
struct Members {
    sort: u32,
    quotes: HashMap<String, Value>,
    attempted: usize,
    stale: bool,
    ticket: u32,
    name: String,
    busy: bool,
    error: String,
    rows: Vec<Value>,
    input: Vec<u8>,
    output: String,
}
thread_local! {static MEMBERS:RefCell<Members>=RefCell::default();}

#[no_mangle]
pub extern "C" fn members_input(len: usize) -> *mut u8 {
    MEMBERS.with_borrow_mut(|s| {
        s.input.resize(len, 0);
        s.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn members_begin() -> u32 {
    MEMBERS.with_borrow_mut(|s| {
        s.ticket = s.ticket.wrapping_add(1);
        s.name = String::from_utf8_lossy(&s.input).into_owned();
        s.quotes.clear();
        s.attempted = 0;
        s.stale = false;
        s.sort = 0;
        s.busy = true;
        s.error.clear();
        s.rows.clear();
        s.ticket
    })
}
#[no_mangle]
pub extern "C" fn members_reply(ticket: u32, ok: bool) -> bool {
    MEMBERS.with_borrow_mut(|s| {
        if ticket != s.ticket {
            return false;
        }
        if ok {
            let Ok(mut data) = serde_json::from_slice::<Value>(&s.input) else {
                return false;
            };
            if data["stale"] == true {
                s.error = format!("成分名单为缓存：{}", string(&data, "error"));
            }
            s.rows = data["rows"]
                .as_array_mut()
                .map(std::mem::take)
                .unwrap_or_default();
        } else {
            s.error = String::from_utf8_lossy(&s.input).into_owned();
        }
        s.busy = false;
        true
    })
}
#[no_mangle]
pub extern "C" fn members_update(ticket: u32, count: usize, sort: u32) -> bool {
    MEMBERS.with_borrow_mut(|s| {
        if s.ticket != ticket { return false; }
        if count == 0 {
            s.sort = sort.min(3);
            return true;
        }
        let Ok(data) = serde_json::from_slice::<Value>(&s.input) else { return false };
        s.attempted += count;
        s.stale |= data["stale"] == true;
        if let Some(quotes) = data["quotes"].as_array() {
            for q in quotes {
                s.quotes.insert(string(q,"symbol").to_owned(),q.clone());
            }
        }
        true
    })
}

impl Members {
    fn quote(&self, i: usize) -> &Value {
        self.quotes.get(string(&self.rows[i],"symbol")).unwrap_or(&Value::Null)
    }
    fn summary(&self) -> String {
        if self.rows.is_empty() {return String::new()}
        let (mut up,mut down,mut flat) = (0,0,0);
        for i in 0..self.rows.len() {
            if let Some(v) = self.quote(i)["change_percent"].as_f64() {
                if v>0. {up+=1} else if v<0. {down+=1} else {flat+=1}
            }
        }
        let n = self.rows.len();
        let mut html = format!("<b class='rise'>涨 {up}</b>　<b class='fall'>跌 {down}</b>　平 {flat}");
        if self.attempted<n {
            let _=write!(html,"　读取报价 {}/{n}",self.attempted);
        } else if up+down+flat<n {
            let _=write!(html,"　缺报价 {}",n-up-down-flat);
        }
        if self.stale {html.push_str("　含过期缓存")}
        html
    }
    fn table(&self) -> String {
        if self.rows.is_empty() { return String::new() }
        let mut ids: Vec<_> = (0..self.rows.len()).collect();
        let field = if self.sort<2 {"change_percent"} else {"price"};
        let value = |i| self.quote(i)[field].as_f64();
        ids.sort_by(|&i,&j| match (value(i), value(j)) {
            (Some(a),Some(b)) if self.sort%2==0 => b.total_cmp(&a),
            (Some(a),Some(b)) => a.total_cmp(&b),
            (Some(_),None)=>Ordering::Less,
            (None,Some(_))=>Ordering::Greater,
            _=>Ordering::Equal,
        });
        let scale = ids.iter().filter_map(|&i| self.quote(i)["change_percent"].as_f64()).map(f64::abs).fold(0.01,f64::max);
        let mut html=String::from("<table><thead><tr><th>股票</th>");
        for (key,label) in [(2,"最新价"),(0,"涨跌幅")] {
            let active = self.sort/2==key/2;
            let (aria,arrow,next) = if !active {("none","↕",key)} else if self.sort==key {("descending","↓",key+1)} else {("ascending","↑",key)};
            let _=write!(html,"<th aria-sort='{aria}'><button data-sort='{next}'>{label} {arrow}</button></th>");
        }
        html.push_str("<th>报价时间</th><th>操作</th></tr></thead><tbody>");
        for i in ids {
            let q=self.quote(i);
            let item=&self.rows[i];
            let price=q["price"].as_f64().map(|v|number(v,if v<1. {4}else{2})).unwrap_or_else(||"—".into());
            let mut change=String::from("—");
            if let Some(v)=q["change_percent"].as_f64() {
                let class=if v>0. {"rise"} else if v<0. {"fall"} else {"flat"};
                let width=v.abs()/scale*50.;
                change=format!("<span class='member-change {class}'><i aria-hidden='true'><em style='width:{width:.2}%'></em></i>{v:+.2}%</span>");
            }
            let updated=string(q,"update_time");
            let time=escape(updated.get(5..16).unwrap_or(first(updated,"—")));
            let _=write!(html,"<tr data-index='{i}'><td><button data-open>{}<small>{}</small></button></td><td>{price}</td><td>{change}</td><td>{time}</td><td><button data-favorite>关注</button> <button data-single>扫描</button></td></tr>",text(&item["name"]),text(&item["symbol"]));
        }
        html.push_str("</tbody></table>");
        html
    }
}

#[no_mangle]
pub extern "C" fn members_render(part: u32) -> *const u8 {
    MEMBERS.with_borrow_mut(|s|{
        s.output=match part{
            0=>"<div class='radar-members-content'><header class='radar-header'><h3 id='radar-members-title'></h3><button autofocus aria-label='关闭成分股' data-close>关闭</button></header><div class='radar-toolbar'><button data-scan>扫描全部成分股</button><button data-emotion>查看板块情绪</button><button data-retry>刷新报价</button><span data-progress role='status'></span></div><div data-msg style='display:contents'></div><div class='radar-member-list'></div></div>".into(),
            1=>format!("{} · 成分股{}",s.name,if !s.busy&&s.error.is_empty(){format!("（{}）",s.rows.len())}else{String::new()}),
            2 if s.busy=>"<p role='status'>正在读取成分股…</p>".into(),
            2 if !s.error.is_empty()=>format!("<div class='radar-warning' role='alert'>{} <button data-retry>重试</button></div>",escape(&s.error)),
            2 if s.rows.is_empty()=>"<p role='status'>数据源暂未提供这个板块的成分股。</p>".into(),
            3=>s.table(),
            4=>s.summary(),
            _=>String::new(),
        };s.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn members_size() -> usize {
    MEMBERS.with_borrow(|s| s.output.len())
}
#[no_mangle]
pub extern "C" fn members_state() -> u32 {
    MEMBERS.with_borrow(|s| u32::from(s.busy) | (u32::from(!s.rows.is_empty()) << 1))
}
