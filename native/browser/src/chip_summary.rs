//! Disclosure state, pagination and markup for the current OpenD chip snapshot.
use std::{cell::RefCell, fmt::Write};

#[derive(Default)]
struct Panel {
    open: bool,
    us: bool,
    offset: u32,
    ticket: u32,
    pending: bool,
    total: f64,
    input: Vec<u8>,
    html: String,
    url: String,
}

const SIZE: u32 = 20;
const LOADING: &str = "<p role=\"status\">读取中…</p>";

thread_local! {static PANEL:RefCell<Panel>=RefCell::default();}

fn escape(output: &mut String, input: &str) {
    for c in input.chars() {
        match c {
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '&' => output.push_str("&amp;"),
            _ => output.push(c),
        }
    }
}

#[no_mangle]
pub extern "C" fn chip_init(us: bool) {
    PANEL.with_borrow_mut(|p| {
        *p = Panel {
            us,
            html: LOADING.into(),
            ..Panel::default()
        }
    });
}

#[no_mangle]
pub extern "C" fn chip_action(action: u8) -> u32 {
    PANEL.with_borrow_mut(|s| {
        match action {
            0 => {
                s.open = false;
                s.pending = false;
                return 0;
            }
            1 if !s.open => s.open = true,
            2 if s.open && s.offset >= SIZE => s.offset -= SIZE,
            3 if s.open && ((s.offset as f64) + f64::from(SIZE)) < s.total => {
                s.offset = s.offset.saturating_add(SIZE)
            }
            4 if s.open => {}
            _ => return 0,
        }
        s.pending = true;
        s.ticket = s.ticket.wrapping_add(1).max(1);
        s.html = LOADING.into();
        s.url = format!(
            "/api/chips/summary?market={}&offset={}&limit={SIZE}",
            if s.us { "US" } else { "CN" },
            s.offset
        );
        s.ticket
    })
}

#[no_mangle]
pub extern "C" fn chip_input(size: usize) -> *mut u8 {
    PANEL.with_borrow_mut(|s| {
        s.input.resize(size, 0);
        s.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn chip_output(which: u8) -> *const u8 {
    PANEL.with_borrow(|s| output(s, which).as_ptr())
}
#[no_mangle]
pub extern "C" fn chip_length(which: u8) -> usize {
    PANEL.with_borrow(|s| output(s, which).len())
}
fn output(s: &Panel, which: u8) -> &str {
    match which {
        1 => &s.url,
        2 if s.us => "美股筹码汇总快照",
        2 => "沪深筹码汇总快照",
        _ => &s.html,
    }
}

#[no_mangle]
pub extern "C" fn chip_error(ticket: u32) -> bool {
    PANEL.with_borrow_mut(|s| {
        if !s.pending || s.ticket != ticket {
            return false;
        }
        s.pending = false;
        let mut html = String::from("<p role=\"alert\">");
        escape(&mut html, &String::from_utf8_lossy(&s.input));
        html.push_str(" <button data-chip=\"4\">重试</button></p>");
        s.html = html;
        true
    })
}

#[no_mangle]
pub extern "C" fn chip_page(ticket: u32, total: f64, has_rows: bool) -> bool {
    PANEL.with_borrow_mut(|s|{
        if !s.pending || s.ticket!=ticket{return false}
        s.total=total;
        s.html.clear();
        s.html.push_str("<p>");
        escape(&mut s.html,&String::from_utf8_lossy(&s.input));
        s.html.push_str(" · 当前快照，仅用于查看当次查询结果。</p>");
        if has_rows{s.html.push_str("<div class=\"market-table-scroll\"><table class=\"market-table chip-snapshot\"><thead><tr><th>证券</th><th>获利比例</th><th>筹码区间重合度</th></tr></thead><tbody>")}
        else{s.html.push_str("<p>当前页没有筹码记录</p>")}
        true
    })
}

// The browser supplies the same locale-independent Number.toFixed strings as V1.
#[no_mangle]
pub extern "C" fn chip_row(symbol_bytes: usize, profit_bytes: usize) {
    PANEL.with_borrow_mut(|s| {
        let Some((symbol, rest)) = s.input.split_at_checked(symbol_bytes) else {
            return;
        };
        let Some((profit, overlap)) = rest.split_at_checked(profit_bytes) else {
            return;
        };
        s.html.push_str("<tr>");
        for text in [symbol, profit, overlap] {
            s.html.push_str("<td>");
            escape(&mut s.html, &String::from_utf8_lossy(text));
            s.html.push_str("</td>");
        }
        s.html.push_str("</tr>");
    })
}

#[no_mangle]
pub extern "C" fn chip_finish(has_rows: bool) {
    PANEL.with_borrow_mut(|s| {
        s.pending = false;
        if has_rows {
            s.html.push_str("</tbody></table></div>")
        }
        for (action, label, disabled) in [
            (2, "上一页", s.offset == 0),
            (3, "下一页", (s.offset as f64) + f64::from(SIZE) >= s.total),
        ] {
            write!(
                s.html,
                "<button data-chip=\"{action}\"{}>{label}</button>",
                if disabled { " disabled" } else { "" }
            )
            .unwrap();
        }
    })
}
