//! Browser directory matching and the submit decision while remote search is pending.
use super::js_text::{case_units, js_space, trimmed};
use std::cell::RefCell;

#[derive(Default)]
struct Search {
    input: Vec<u16>,
    keyword: Vec<u16>,
}

thread_local! { static STATE:RefCell<Search>=RefCell::default(); }

#[no_mangle]
pub extern "C" fn search_input(len: usize) -> *mut u16 {
    STATE.with_borrow_mut(|s| {
        s.input.resize(len, 0);
        s.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn search_keyword() -> usize {
    STATE.with_borrow_mut(|s| {
        let compact: Vec<_> = s.input.iter().copied().filter(|v| !js_space(*v)).collect();
        s.keyword = case_units(&compact, false);
        s.keyword.len()
    })
}

#[no_mangle]
pub extern "C" fn search_key_ptr() -> *const u16 {
    STATE.with_borrow(|s| s.keyword.as_ptr())
}

fn prefix(s: &[u16], ascii: &[u8]) -> bool {
    s.iter()
        .take(ascii.len())
        .copied()
        .eq(ascii.iter().copied().map(u16::from))
}

fn cn_code(code: &[u16]) -> bool {
    code.len() == 9
        && (prefix(code, b"SH.") || prefix(code, b"SZ."))
        && code[3..].iter().all(|v| (48..=57).contains(v))
}

fn ticker(code: &[u16]) -> bool {
    (1..=12).contains(&code.len()) && code.iter().all(|&v| matches!(v, 46 | 48..=57 | 65..=90))
}

fn includes(text: &[u16], part: &[u16]) -> bool {
    part.is_empty() || text.windows(part.len()).any(|w| w == part)
}

#[no_mangle]
pub extern "C" fn search_known(us: bool) -> bool {
    STATE.with_borrow(|s| {
        if us {
            prefix(&s.input, b"US.")
        } else {
            cn_code(&s.input)
        }
    })
}

// 0 = miss, 1 = substring, 2 = exact. Locale-dependent collation remains with the browser.
#[no_mangle]
pub extern "C" fn search_rank(code_len: usize) -> u32 {
    STATE.with_borrow(|s| {
        let (code, name) = s.input.split_at(code_len);
        let symbol = case_units(code, false);
        let label = case_units(name, false);
        let keyword = &s.keyword;
        let compact: Vec<_> = label.iter().copied().filter(|v| !js_space(*v)).collect();
        if !includes(&symbol, keyword) && !includes(&compact, keyword) {
            return 0;
        }
        let exact = symbol == *keyword
            || label == *keyword
            || case_units(code.get(3..).unwrap_or_default(), false) == *keyword;
        if exact {
            2
        } else {
            1
        }
    })
}

// Return 0 for blank, 1 to choose the highlighted result, 2 to submit the typed code, 3 to show the prompt.
#[no_mangle]
pub extern "C" fn search_submit(
    query_len: usize,
    code_len: usize,
    us: bool,
    has_row: bool,
    navigated: bool,
) -> u32 {
    STATE.with_borrow(|s| {
        let (query, item) = s.input.split_at(query_len);
        let (symbol, name) = item.split_at(code_len);
        let input = case_units(trimmed(query), true);
        if input.is_empty() {
            return 0;
        }
        let bare = us && ticker(&input);
        let full = if us {
            prefix(&input, b"US.") && ticker(&input[3..])
        } else {
            cn_code(&input)
        };
        if has_row
            && !full
            && (!bare
                || navigated
                || (prefix(symbol, b"US.") && symbol[3..] == input)
                || includes(&case_units(name, true), &input))
        {
            1
        } else if full || bare {
            2
        } else {
            3
        }
    })
}
