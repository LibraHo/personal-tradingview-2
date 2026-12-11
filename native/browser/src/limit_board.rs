//! Limit-up board table, filters, sort order and refresh state. ICU supplies locale ranks and display text.
use serde::Deserialize;
use std::{cell::RefCell, cmp::Ordering, fmt::Write};

const LABELS: [&str; 14] = [
    "股票",
    "封板状态",
    "连板",
    "现价",
    "涨跌幅",
    "首封时间",
    "最近封板",
    "开板次数",
    "封单金额",
    "成交额",
    "封单 / 成交额",
    "封单 / 流通市值",
    "换手率",
    "行业",
];
const GROUPS: [&str; 4] = ["全部封板", "首封未开", "回封", "炸板"];
const STATUS: [&str; 4] = ["封板", "回封", "首封未开", "炸板"];

#[derive(Deserialize)]
struct Stock {
    name: String,
    symbol: String,
    industry: String,
    search: [String; 3],
    rank: [Option<usize>; 3],
    numeric: [Option<f64>; 11],
    display: [String; 11],
}
impl Stock {
    fn status(&self, group: usize) -> usize {
        if group == 3 {
            3
        } else {
            match self.numeric[5] {
                None => 0,
                Some(n) if n > 0. => 1,
                _ => 2,
            }
        }
    }
    fn key(&self, col: usize, group: usize, status: &[usize; 4]) -> Option<f64> {
        match col {
            0 => self.rank[0].map(|v| v as f64),
            1 => Some(status[self.status(group)] as f64),
            13 => self.rank[1].map(|v| v as f64),
            5 | 6 => valid_time(self.numeric[col - 2]),
            _ => self.numeric[col - 2],
        }
    }
}
fn valid_time(n: Option<f64>) -> Option<f64> {
    n.filter(|&v| {
        v > 0. && v.fract() == 0. && v < 240000. && v as u32 % 100 < 60 && v as u32 / 100 % 100 < 60
    })
}
fn clock(n: Option<f64>) -> String {
    if let Some(n) = valid_time(n) {
        let v = n as u32;
        format!("{:02}:{:02}:{:02}", v / 10000, v / 100 % 100, v % 100)
    } else {
        "—".to_owned()
    }
}
#[derive(Deserialize)]
struct Data {
    sealed: Vec<Stock>,
    broken: Vec<Stock>,
    dates: Vec<String>,
    source: String,
    date: String,
    updated: String,
    stale: bool,
    error: String,
    rate: String,
    status: [usize; 4],
}
struct Board {
    group: usize,
    level: usize,
    sort: usize,
    asc: bool,
    query: String,
    data: Option<Data>,
    dates: Vec<String>,
    busy: bool,
    error: String,
    ticket: u32,
    input: Vec<u8>,
    text: String,
}
impl Default for Board {
    fn default() -> Self {
        Self {
            group: 0,
            level: 0,
            sort: 2,
            asc: false,
            query: String::new(),
            data: None,
            dates: Vec::new(),
            busy: true,
            error: String::new(),
            ticket: 0,
            input: Vec::new(),
            text: String::new(),
        }
    }
}
thread_local! {static PANEL:RefCell<Board>=RefCell::default();}
pub(super) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn compare(a: Option<f64>, b: Option<f64>, asc: bool) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, _) => Ordering::Greater,
        (_, None) => Ordering::Less,
        (Some(a), Some(b)) => if asc {
            a.partial_cmp(&b)
        } else {
            b.partial_cmp(&a)
        }
        .unwrap_or(Ordering::Equal),
    }
}
impl Board {
    fn matching<'a>(&'a self, data: &'a Data) -> impl Iterator<Item = (usize, &'a Stock)> + 'a {
        let source = if self.group == 3 {
            &data.broken
        } else {
            &data.sealed
        };
        source.iter().enumerate().filter(|(_, s)| {
            (self.group != 1 || s.numeric[5] == Some(0.))
                && (self.group != 2 || s.numeric[5].is_some_and(|n| n > 0.))
                && (self.group == 3
                    || match self.level {
                        1 => s.numeric[0] == Some(1.),
                        2 => s.numeric[0].is_some_and(|v| v >= 2.),
                        _ => true,
                    })
                && s.search.iter().any(|v| v.contains(&self.query))
        })
    }
    fn filtered<'a>(&'a self, data: &'a Data) -> Vec<(usize, &'a Stock)> {
        let mut out: Vec<_> = self.matching(data).collect();
        out.sort_by(|(_, a), (_, b)| {
            compare(
                a.key(self.sort, self.group, &data.status),
                b.key(self.sort, self.group, &data.status),
                self.asc,
            )
            .then_with(|| {
                if self.sort == 2 {
                    compare(valid_time(a.numeric[3]), valid_time(b.numeric[3]), true)
                } else {
                    Ordering::Equal
                }
            })
            .then(a.rank[2].cmp(&b.rank[2]))
        });
        out
    }
    fn next_asc(&self, i: usize) -> bool {
        if self.sort == i {
            !self.asc
        } else {
            matches!(i, 0 | 1 | 5 | 6 | 13)
        }
    }
    fn heading(&self) -> String {
        let mut html = String::new();
        for (i, label) in LABELS.iter().enumerate() {
            let (sort, icon, paths) = if self.sort != i {
                ("","arrow-up-down","<path d='m21 16-4 4-4-4'/><path d='M17 20V4'/><path d='m3 8 4-4 4 4'/><path d='M7 4v16'/>")
            } else if self.asc {
                (
                    " aria-sort='ascending'",
                    "arrow-up",
                    "<path d='m5 12 7-7 7 7'/><path d='M12 19V5'/>",
                )
            } else {
                (
                    " aria-sort='descending'",
                    "arrow-down",
                    "<path d='M12 5v14'/><path d='m19 12-7 7-7-7'/>",
                )
            };
            let direction = if self.next_asc(i) { "升序" } else { "降序" };
            write!(html,"<th scope='col'{sort}><button data-sort='{i}' type='button' class='table-sort' aria-label='{label}' title='{label} · 点击{direction}排列'>{label}<svg xmlns='http://www.w3.org/2000/svg' width='12' height='12' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2' stroke-linecap='round' stroke-linejoin='round' class='lucide lucide-{icon}' aria-hidden='true'>{paths}</svg></button></th>").unwrap();
        }
        html.push_str("<th scope='col'>操作</th>");
        html
    }
    fn render(&self, part: u32) -> String {
        if part == 0 {
            return include_str!("limit_board_shell.html").into();
        }
        if part == 1 {
            let mut s = String::from("<option value=''>最新交易日</option>");
            for d in &self.dates {
                write!(s, "<option>{}</option>", escape(d)).unwrap();
            }
            return s;
        }
        if part == 2 {
            let mut s = String::new();
            if self.busy {
                s.push_str("<p role='status'>正在读取行情…</p>");
            }
            if !self.error.is_empty() {
                write!(
                    s,
                    "<p class='radar-warning' role='alert'>{}{}</p>",
                    if self.data.is_some() {
                        "刷新失败，保留上次快照。"
                    } else {
                        ""
                    },
                    escape(&self.error)
                )
                .unwrap();
            }
            return s;
        }
        if part == 3 {
            return self.heading();
        }
        if part == 4 {
            return GROUPS
                .iter()
                .enumerate()
                .map(|(i, k)| {
                    format!(
                        "<button type='button' data-group='{i}' aria-pressed='{}'>{k}</button>",
                        i == self.group
                    )
                })
                .collect();
        }
        let Some(data) = &self.data else {
            return String::new();
        };
        let mut html = String::new();
        match part {
            5 => {
                write!(
                    html,
                    "<p class='radar-meta'>行情日期 {} · 抓取 {}（北京时间）</p>",
                    escape(&data.date),
                    escape(&data.updated)
                )
                .unwrap();
                if data.stale {
                    write!(html,"<p role='alert' class='radar-warning'>上游更新失败，正在显示该交易日缓存。{}</p>",escape(&data.error)).unwrap();
                }
                let reopens = data
                    .sealed
                    .iter()
                    .filter(|s| s.numeric[5].is_none())
                    .count();
                let streaks = data
                    .sealed
                    .iter()
                    .filter(|s| s.numeric[0].is_none())
                    .count();
                if reopens > 0 {
                    write!(html,"<p class='radar-warning'>有 {reopens} 只股票缺少开板次数，回封总数暂不可用。首封和回封筛选只显示有开板记录的股票。</p>").unwrap();
                }
                if streaks > 0 {
                    write!(html,"<p class='radar-warning'>有 {streaks} 只股票缺少连板天数，按连板高度筛选时会跳过这些股票。</p>").unwrap();
                }
                let resealed = if reopens > 0 {
                    "—".into()
                } else {
                    data.sealed
                        .iter()
                        .filter(|s| s.numeric[5].is_some_and(|v| v > 0.))
                        .count()
                        .to_string()
                };
                html.push_str("<div class='lb-metrics'>");
                for (label, value) in ["封板", "其中回封", "炸板", "封板率"].iter().zip([
                    data.sealed.len().to_string(),
                    resealed,
                    data.broken.len().to_string(),
                    data.rate.clone(),
                ]) {
                    write!(
                        html,
                        "<div><span>{label}</span><strong>{}</strong></div>",
                        escape(&value)
                    )
                    .unwrap();
                }
                html.push_str("</div>");
            }
            6 => {
                for (i, s) in self.filtered(data) {
                    write!(html,"<tr><td><button class='radar-name' data-open='{i}'>{}</button><small>{}</small></td><td>{}</td>",escape(&s.name),escape(&s.symbol),STATUS[s.status(self.group)]).unwrap();
                    for (j, value) in s.display.iter().enumerate() {
                        let value = if j == 3 || j == 4 {
                            clock(s.numeric[j])
                        } else {
                            escape(value)
                        };
                        write!(html, "<td>{value}</td>").unwrap();
                    }
                    write!(html,"<td>{}</td><td><button type='button' data-plan='{i}'>建打板计划</button></td></tr>",escape(&s.industry)).unwrap();
                }
            }
            7 => {
                let n = self.matching(data).count();
                write!(html,"{} · 回封为当前封板且有开板记录；炸板为盘中触板、当前未封住。封板率按两池去重计算。",if n==0{"当前筛选没有匹配股票".into()}else{format!("{n} 只股票")}).unwrap();
            }
            8 => html = data.source.clone(),
            _ => {}
        }
        html
    }
}
#[no_mangle]
pub extern "C" fn board_input(n: usize) -> *mut u8 {
    PANEL.with_borrow_mut(|p| {
        p.input.resize(n, 0);
        p.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn board_begin(clear: bool) -> u32 {
    PANEL.with_borrow_mut(|p| {
        p.ticket = p.ticket.wrapping_add(1);
        p.error.clear();
        p.busy = true;
        if clear {
            p.data = None;
        }
        p.ticket
    })
}
#[no_mangle]
pub extern "C" fn board_reply(ticket: u32, success: bool) -> bool {
    PANEL.with_borrow_mut(|p| {
        if p.ticket != ticket {
            return false;
        }
        if success {
            let Ok(data) = serde_json::from_slice::<Data>(&p.input) else {
                return false;
            };
            p.dates = data.dates.clone();
            p.data = Some(data);
        } else {
            p.error = String::from_utf8_lossy(&p.input).into_owned();
        }
        p.busy = false;
        true
    })
}
#[no_mangle]
pub extern "C" fn board_action(op: u32, v: usize) {
    PANEL.with_borrow_mut(|p| match op {
        0 if v < 4 => p.group = v,
        1 if v < 3 => p.level = v,
        2 if v < LABELS.len() => {
            p.asc = p.next_asc(v);
            p.sort = v;
        }
        3 => p.query = String::from_utf8_lossy(&p.input).into_owned(),
        _ => {}
    })
}
#[no_mangle]
pub extern "C" fn board_state() -> u32 {
    PANEL.with_borrow(|p| u32::from(p.data.is_some()) | (p.group as u32) << 1)
}
#[no_mangle]
pub extern "C" fn board_render(part: u32) -> *const u8 {
    PANEL.with_borrow_mut(|p| {
        p.text = p.render(part);
        p.text.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn board_len() -> usize {
    PANEL.with_borrow(|p| p.text.len())
}
