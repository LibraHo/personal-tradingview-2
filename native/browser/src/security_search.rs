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

// Keep row objects in the host by slot. WASM owns insertion order, eviction, and expiry.
// Map.set preserves the order of an existing key, including when a quote refreshes.
#[derive(Default)]
struct DirectoryMemory {
    cache: Slots,
    candidates: Slots,
    order: Vec<u32>,
}

#[derive(Default)]
struct Slots {
    entries: std::collections::HashMap<Vec<u16>, (u32, f64)>,
    order: std::collections::VecDeque<Vec<u16>>,
    free: Vec<u32>,
    next: u32,
}

impl Slots {
    fn evict_first(&mut self) {
        if let Some(key) = self.order.pop_front() {
            let (slot, _) = self.entries.remove(&key).unwrap();
            self.free.push(slot);
        }
    }

    fn store(
        &mut self,
        key: &[u16],
        capacity: usize,
        expires: f64,
        evict_before_update: bool,
    ) -> u32 {
        if evict_before_update && self.order.len() == capacity {
            self.evict_first();
        }
        if let Some(entry) = self.entries.get_mut(key) {
            entry.1 = expires;
            return entry.0;
        }
        if self.order.len() == capacity {
            self.evict_first();
        }
        let slot = self.free.pop().unwrap_or_else(|| {
            let slot = self.next;
            self.next += 1;
            slot
        });
        self.order.push_back(key.to_owned());
        self.entries.insert(key.to_owned(), (slot, expires));
        slot
    }
}

thread_local! {static DIRECTORY: RefCell<DirectoryMemory> = RefCell::default();}

#[no_mangle]
pub extern "C" fn search_cache_lookup(now: f64) -> i32 {
    STATE.with_borrow(|s| {
        DIRECTORY.with_borrow(|d| {
            d.cache
                .entries
                .get(&s.input)
                .filter(|(_, expiry)| *expiry > now)
                .map_or(-1, |(i, _)| *i as i32)
        })
    })
}
#[no_mangle]
pub extern "C" fn search_cache_save(now: f64, rows: usize, stale: bool) -> i32 {
    if stale && rows == 0 {
        return -1;
    }
    STATE.with_borrow(|s| {
        DIRECTORY.with_borrow_mut(|d| {
            d.cache
                .store(&s.input, 64, now + if stale { 3000. } else { 60000. }, true)
                as i32
        })
    })
}
#[no_mangle]
pub extern "C" fn search_candidate_save() -> u32 {
    STATE.with_borrow(|s| {
        DIRECTORY.with_borrow_mut(|d| d.candidates.store(&s.input, 512, 0., false))
    })
}
#[no_mangle]
pub extern "C" fn search_candidate_order() -> *const u32 {
    DIRECTORY.with_borrow_mut(|d| {
        d.order.clear();
        d.order
            .extend(d.candidates.order.iter().map(|k| d.candidates.entries[k].0));
        d.order.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn search_candidate_count() -> usize {
    DIRECTORY.with_borrow(|d| d.candidates.order.len())
}
#[no_mangle]
pub extern "C" fn search_retry_delay(refreshing: bool, rows: usize) -> u32 {
    if refreshing && rows == 0 {
        2500
    } else {
        0
    }
}

// Each mounted combobox has its own WASM instance, including the active request generation.
#[derive(Default)]
struct SearchView {
    open: bool,
    composing: bool,
    loading: bool,
    navigated: bool,
    selected: usize,
    generation: u32,
}

thread_local! { static VIEW: RefCell<SearchView> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn search_view_flags() -> u32 {
    VIEW.with_borrow(|s| {
        u32::from(s.open)
            | u32::from(s.composing) << 1
            | u32::from(s.loading) << 2
            | u32::from(s.navigated) << 3
    })
}
#[no_mangle]
pub extern "C" fn search_view_selected() -> usize {
    VIEW.with_borrow(|s| s.selected)
}

#[no_mangle]
pub extern "C" fn search_view_open(open: bool) {
    VIEW.with_borrow_mut(|s| s.open = open);
}

#[no_mangle]
pub extern "C" fn search_view_compose(active: bool) {
    VIEW.with_borrow_mut(|s| s.composing = active);
}

#[no_mangle]
pub extern "C" fn search_view_input(nonempty: bool) {
    VIEW.with_borrow_mut(|s| {
        s.selected = 0;
        s.navigated = false;
        s.loading = nonempty;
        s.open = true;
    });
}

#[no_mangle]
pub extern "C" fn search_view_move(down: bool, count: usize) {
    VIEW.with_borrow_mut(|s| {
        s.open = true;
        s.navigated = true;
        s.selected = if down {
            s.selected.saturating_add(1)
        } else {
            s.selected.saturating_sub(1)
        }
        .min(count.saturating_sub(1));
    });
}

#[no_mangle]
pub extern "C" fn search_view_hover(index: usize) {
    VIEW.with_borrow_mut(|s| s.selected = index);
}

#[no_mangle]
pub extern "C" fn search_view_begin(nonempty: bool, cached: bool) -> u32 {
    VIEW.with_borrow_mut(|s| {
        s.generation = s.generation.wrapping_add(1).max(1);
        s.loading = s.open && !s.composing && nonempty && !cached;
        if s.loading {
            s.generation
        } else {
            0
        }
    })
}

#[no_mangle]
pub extern "C" fn search_view_receive(ticket: u32, count: usize, success: bool) -> bool {
    VIEW.with_borrow_mut(|s| {
        if s.generation != ticket {
            return false;
        }
        s.loading = false;
        if success {
            s.selected = s.selected.min(count.saturating_sub(1));
        }
        true
    })
}
