//! Indicator lookup and guide navigation. Entry indices refer to the caller's catalog.
use std::cell::RefCell;

const FEATURED: [&str; 5] = [
    "SIXPULSE_SIGNAL",
    "SIXPULSE",
    "FULAI",
    "HAOYUNLAI_WAVE",
    "MSIGM8",
];

fn alias(name: &str) -> &'static str {
    match name {
        "VORTEX" => "VI 涡旋 渦旋 涡流 渦流 趋势 趨勢",
        "NINE" => "神奇九转 神奇九轉 九转序列 TD9 TD Sequential 高九 低九",
        "HOURLY_RVOL" => "量比 一小时 1小时 60分钟 同时段 放量 RVOL",
        "DAILY_RVOL" => "量比 日量比 全天 日均量 相对成交量 RVOL",
        "HALFDAY_RVOL" => "量比 同时段相对成交量 上午 下午 半日放量 RVOL",
        "MSIGM8" => "MACD SHORT MAI MACD突破",
        "SIXPULSE" => "六脉副图 六脉神剑 六项共振 Mai",
        "SIXPULSE_SIGNAL" => "六脉主图 六脉神剑 上下车 Mai",
        "CHIEF_RESONANCE" => "主升吸筹共振 主图 共振买点",
        "CHIEF_RESONANCE_PANE" => "主升吸筹共振 副图 共振买点",
        "HAOYUNLAI_WAVE" => "好运来 抄底王 抄底预警 转强确认 破位移出 2小时 120分钟",
        "EXPMA" => "指数平均数 指数移动平均线 双指数均线 双线 快慢线 EMA12 EMA50",
        "ORB5" => "开盘区间 开盘高低线",
        "VOLUME" => "成交量 量能",
        "SMA" => "MA 简单均线",
        "EMA" => "指数均线",
        _ => "",
    }
}

#[derive(Default)]
struct Guide {
    entries: Vec<(String, String)>,
    order: Vec<u32>,
    matches: Vec<u32>,
    selected: Option<u32>,
    input: Vec<u8>,
}
thread_local! { static STATE:RefCell<Guide>=RefCell::default(); }

#[no_mangle]
pub extern "C" fn guide_reset() {
    STATE.with_borrow_mut(|s| *s = Guide::default());
}

#[no_mangle]
pub extern "C" fn guide_input(len: usize) -> *mut u8 {
    STATE.with_borrow_mut(|s| {
        s.input.resize(len, 0);
        s.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn guide_register(name_bytes: usize) {
    STATE.with_borrow_mut(|s| {
        let (name, label) = s.input.split_at(name_bytes);
        let name = std::str::from_utf8(name).unwrap();
        let label = std::str::from_utf8(label).unwrap();
        let text = format!("{name} {label} {}", alias(name)).to_lowercase();
        s.order.push(s.entries.len() as u32);
        s.entries.push((name.to_owned(), text));
    });
}

#[no_mangle]
pub extern "C" fn guide_featured() {
    STATE.with_borrow_mut(|s| {
        s.order.sort_by_key(|i| {
            FEATURED
                .iter()
                .position(|&n| n == s.entries[*i as usize].0)
                .unwrap_or(FEATURED.len())
        })
    });
}

#[no_mangle]
pub extern "C" fn guide_hash() {
    STATE.with_borrow_mut(|s| {
        let name = std::str::from_utf8(&s.input).unwrap().strip_prefix('#');
        s.selected = s
            .order
            .iter()
            .copied()
            .find(|&i| Some(s.entries[i as usize].0.as_str()) == name)
            .or_else(|| s.order.first().copied());
    });
}

#[no_mangle]
pub extern "C" fn guide_choose(index: u32) {
    STATE.with_borrow_mut(|s| {
        if s.matches.contains(&index) {
            s.selected = Some(index);
        }
    });
}

#[no_mangle]
pub extern "C" fn guide_query() -> usize {
    STATE.with_borrow_mut(|s| {
        let query = std::str::from_utf8(&s.input).unwrap().to_lowercase();
        // ECMAScript whitespace includes BOM and excludes NEXT LINE.
        let terms: Vec<_> = query
            .split(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
            .filter(|t| !t.is_empty())
            .collect();
        s.matches.clear();
        s.matches.extend(
            s.order
                .iter()
                .copied()
                .filter(|&i| terms.iter().all(|t| s.entries[i as usize].1.contains(t))),
        );
        s.matches.len()
    })
}

#[no_mangle]
pub extern "C" fn guide_matches() -> *const u32 {
    STATE.with_borrow(|s| s.matches.as_ptr())
}

#[no_mangle]
pub extern "C" fn guide_current() -> i32 {
    STATE.with_borrow(|s| {
        s.selected
            .filter(|i| s.matches.contains(i))
            .or_else(|| s.matches.first().copied())
            .map_or(-1, |i| i as i32)
    })
}

// The output consists of tag, little-endian byte length and UTF-8 text for each node.
thread_local! { static ARTICLE:RefCell<Vec<u8>>=const {RefCell::new(Vec::new())}; }

#[no_mangle]
pub extern "C" fn guide_article(name_bytes: usize, has_source: bool) -> usize {
    use crate::guide_text::{example, reading, rules, special};
    STATE.with_borrow(|s|ARTICLE.with_borrow_mut(|out|{
        out.clear();
        let (name,description)=s.input.split_at(name_bytes);
        let name=std::str::from_utf8(name).unwrap();
        let description=std::str::from_utf8(description).unwrap();
        let custom=special(name);
        let intro=reading(name);
        if custom.is_empty() && description.is_empty() && intro.is_empty(){return 0;}
        let mut add=|tag:u8,text:&str|{
            out.push(tag);
            out.extend_from_slice(&(text.len() as u32).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        };
        if custom.is_empty(){
            for p in [description,intro] {if !p.is_empty(){add(0,p);}}
        } else {for p in custom {add(0,p);}}
        let signals=rules(name);
        if !signals.is_empty(){
            add(1,"触发点是怎样算出来的");
            for rule in signals {add(0,rule);}
        }
        let observation=example(name);
        if !observation.is_empty(){
            add(1,"读图示例 · 可以怎样定义触发点");
            add(0,observation);
            add(2,"图上持续绘制指标值，示例条件可用于读图比较。");
        }
        add(0,"核对提示时请使用同一周期和参数。上穿指上一根在对方下方或相等、本根严格高于对方；下穿反向比较。当前 K 线的收盘价随行情更新，收线后才能核对最终值。");
        if has_source {add(3,"查看原始指标说明");}
        out.len()
    }))
}

#[no_mangle]
pub extern "C" fn guide_article_data() -> *const u8 {
    ARTICLE.with_borrow(|out| out.as_ptr())
}
