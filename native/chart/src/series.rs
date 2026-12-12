//! Numeric series snapshots in timeline index order. Original row objects stay
//! with the browser for public event data and user-defined series fields.
use std::{cell::RefCell, collections::HashMap, ops::Range};

const BLOCK: usize = 32;
type Row = [f64; 5]; // timeline index, open, high, low, close
type Bounds = [Option<(f64, f64)>; 4];

fn include(target: &mut Option<(f64, f64)>, low: f64, high: f64) {
    if low.is_nan() || high.is_nan() {
        return;
    }
    match target {
        Some((lo, hi)) => {
            *lo = lo.min(low);
            *hi = hi.max(high);
        }
        None => *target = Some((low, high)),
    }
}

fn summarize(rows: &[Row]) -> Bounds {
    let mut bounds = [None; 4];
    for row in rows {
        for (i, pair) in bounds.iter_mut().enumerate() {
            include(pair, row[i + 1], row[i + 1]);
        }
    }
    bounds
}

#[derive(Default)]
struct Series {
    rows: Vec<Row>,
    registered: Vec<f64>,
    segments: Vec<u32>,
    blocks: Vec<Bounds>,
    result: [f64; 2],
    price_rows: [u32; 2],
    logical_range: [f64; 4],
}

impl Series {
    fn search(&self, index: f64, direction: i32) -> i32 {
        let i = self.rows.partition_point(|r| r[0] < index);
        if i < self.rows.len() && !(index < self.rows[i][0]) {
            return i as i32;
        }
        match direction {
            0 => -1,
            -1 => i as i32 - 1,
            1 if i < self.rows.len() => i as i32,
            1 => -1,
            _ => -2,
        }
    }

    // Plugins may index additional values on their own rows. Return the same
    // groups used by the reference reducer, including its shared boundary row.
    // The browser retains the JS values and applies the original comparisons.
    fn segments(&mut self, start: f64, end: f64) -> *const u32 {
        let rows = &self.rows;
        self.segments.clear();
        self.segments.push(0);
        let Some((first, last)) = rows.first().zip(rows.last()) else {
            return self.segments.as_ptr();
        };
        let add = |out: &mut Vec<u32>, from: f64, through: f64| {
            let lo = rows.partition_point(|r| r[0] < from);
            let hi = rows.partition_point(|r| !(r[0] > through));
            if lo < hi {
                out.extend([lo as u32, hi as u32]);
            }
        };
        let s = if start.is_nan() {
            start
        } else {
            start.max(first[0])
        };
        let e = if end.is_nan() { end } else { end.min(last[0]) };
        let low = (s / 30.).ceil() * 30.;
        let high = if low.is_nan() || e.is_nan() {
            f64::NAN
        } else {
            low.max((e / 30.).floor() * 30.)
        };
        let head = if low.is_nan() || e.is_nan() {
            f64::NAN
        } else {
            e.min(low)
        };
        add(&mut self.segments, s, head);
        // Skip empty groups in sparse series. Public time indices are integers.
        let mut i = rows.partition_point(|r| r[0] < low);
        while i < rows.len() && low + 1. < high && rows[i][0] < high {
            let next = ((rows[i][0] / 30.).floor() + 1.) * 30.;
            let count = rows[i..].partition_point(|r| r[0] < next).max(1);
            self.segments.extend([i as u32, (i + count) as u32]);
            i += count;
        }
        add(&mut self.segments, high, e);
        self.segments[0] = (self.segments.len() - 1) as u32;
        self.segments.as_ptr()
    }

    fn extent(&mut self, start: f64, end: f64, mask: u32) -> *const f64 {
        let lo = self.rows.partition_point(|r| r[0] < start);
        let hi = self.rows.partition_point(|r| r[0] <= end);
        if lo >= hi || mask == 0 {
            return std::ptr::null();
        }
        let mut result = None;
        let mut merge = |bounds: &Bounds| {
            for (i, range) in bounds.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    if let Some((low, high)) = range {
                        include(&mut result, *low, *high);
                    }
                }
            }
        };
        let full: Range<usize> = lo.div_ceil(BLOCK)..hi / BLOCK;
        if full.is_empty() {
            merge(&summarize(&self.rows[lo..hi]));
        } else {
            if self.blocks.is_empty() {
                self.blocks.extend(self.rows.chunks(BLOCK).map(summarize));
            }
            merge(&summarize(&self.rows[lo..full.start * BLOCK]));
            merge(&summarize(&self.rows[full.end * BLOCK..hi]));
            for block in &self.blocks[full] {
                merge(block);
            }
        }
        if let Some((low, high)) = result {
            self.result = [low, high];
            self.result.as_ptr()
        } else {
            std::ptr::null()
        }
    }
}

thread_local! {static SERIES:RefCell<HashMap<u32,Series>>=RefCell::new(HashMap::new());}

/// Filled indices belong to the set-data revision. Timeline updates can
/// renumber the live browser row objects before the next set-data call.
#[no_mangle]
pub extern "C" fn series_register(id: u32, count: usize) -> *mut f64 {
    SERIES.with_borrow_mut(|all| {
        let values = &mut all.entry(id).or_default().registered;
        values.resize(count, 0.);
        values.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn series_indices(id: u32) -> *const f64 {
    SERIES.with_borrow(|all| {
        all.get(&id)
            .map_or(std::ptr::null(), |s| s.registered.as_ptr())
    })
}

#[no_mangle]
pub extern "C" fn series_buffer(id: u32, count: usize) -> *mut f64 {
    SERIES.with_borrow_mut(|all| {
        let series = all.entry(id).or_default();
        series.rows.resize(count, [0.0; 5]);
        series.blocks.clear();
        series.rows.as_mut_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn series_find(id: u32, index: f64, direction: i32) -> i32 {
    SERIES.with_borrow(|all| all.get(&id).map_or(-1, |s| s.search(index, direction)))
}

/// The anchor can be to the right of the viewport and the last visible price can
/// be to its left. On a sparse calendar these rows need not overlap the viewport.
#[no_mangle]
pub extern "C" fn series_price_rows(id: u32, left: f64, right: f64, global: bool) -> *const u32 {
    SERIES.with_borrow_mut(|all| {
        let Some(s) = all.get_mut(&id) else {
            return std::ptr::null();
        };
        let first = s.search(left, 1);
        if first < 0 {
            return std::ptr::null();
        }
        let last = if global {
            s.rows.len() as i32 - 1
        } else {
            s.search(right, -1)
        };
        if last < 0 {
            return std::ptr::null();
        }
        s.price_rows = [first as u32, last as u32];
        s.price_rows.as_ptr()
    })
}

/// Logical counts include empty timeline slots. Only expose original times
/// when both bounding rows exist and the request does not fall inside a gap.
#[no_mangle]
pub extern "C" fn series_logical_range(id: u32, from: f64, to: f64) -> *const f64 {
    SERIES.with_borrow_mut(|all| {
        let Some(s) = all.get_mut(&id) else {
            return std::ptr::null();
        };
        let Some((first, last)) = s.rows.first().zip(s.rows.last()).map(|(a, b)| (a[0], b[0]))
        else {
            return std::ptr::null();
        };
        let left = s.search(from.floor(), 1);
        let right = s.search(to.ceil(), -1);
        let mut before = from - first;
        let mut after = last - to;
        let gap = left >= 0 && right >= 0 && left > right;
        if !gap {
            if left >= 0 && s.rows[left as usize][0] != first {
                before = s.rows[left as usize][0] - first
            }
            if right >= 0 && s.rows[right as usize][0] != last {
                after = last - s.rows[right as usize][0]
            }
        }
        let bounds = left >= 0 && right >= 0 && !gap;
        s.logical_range = [
            before,
            after,
            if bounds { left as f64 } else { -1. },
            if bounds { right as f64 } else { -1. },
        ];
        s.logical_range.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn series_segments(id: u32, start: f64, end: f64) -> *const u32 {
    SERIES.with_borrow_mut(|all| all.entry(id).or_default().segments(start, end))
}

#[no_mangle]
pub extern "C" fn series_extent(id: u32, start: f64, end: f64, mask: u32) -> *const f64 {
    SERIES.with_borrow_mut(|all| {
        all.get_mut(&id)
            .map_or(std::ptr::null(), |s| s.extent(start, end, mask))
    })
}

#[no_mangle]
pub extern "C" fn series_drop(id: u32) {
    SERIES.with_borrow_mut(|all| all.remove(&id));
}

/// Public plot styles retain only color fields supported by their series type.
/// Bit positions follow the browser's host-field table.
#[no_mangle]
pub extern "C" fn series_color_fields(kind: u8) -> u16 {
    match kind {
        0 | 1 | 2 => 1,
        3 => 0b111,
        4 => 0b111000,
        5 => 0b111111000000,
        _ => 0,
    }
}

#[derive(Default)]
struct CustomValues {
    input: Vec<f64>,
    extrema: [f64; 2],
}
thread_local! {static CUSTOM_VALUES:RefCell<CustomValues>=RefCell::default();}
#[no_mangle]
pub extern "C" fn series_custom_values(size: usize) -> *mut f64 {
    CUSTOM_VALUES.with_borrow_mut(|s| {
        s.input.resize(size, 0.);
        s.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn series_custom_extrema() -> *const f64 {
    CUSTOM_VALUES.with_borrow_mut(|s| {
        let mut high = f64::NEG_INFINITY;
        let mut low = f64::INFINITY;
        for &v in &s.input {
            if v.is_nan() {
                high = f64::NAN;
                low = f64::NAN;
                break;
            }
            if v > high || (v == 0. && high == 0. && v.is_sign_positive()) {
                high = v
            }
            if v < low || (v == 0. && low == 0. && v.is_sign_negative()) {
                low = v
            }
        }
        s.extrema = [high, low];
        s.extrema.as_ptr()
    })
}

/// Debug-build price input bounds, shared by OHLC and scalar series.
#[no_mangle]
pub extern "C" fn series_valid_input(value: f64) -> bool {
    const LIMIT: f64 = 9_007_199_254_740_991.0 / 100.0;
    (-LIMIT..=LIMIT).contains(&value)
}

#[derive(Default)]
struct Fulfilled {
    seen: std::collections::HashSet<u64>,
    ordered: Vec<f64>,
}

impl Fulfilled {
    fn include(&mut self, value: f64) {
        // JS Map compares keys using SameValueZero.
        let key = if value == 0. {
            0
        } else if value.is_nan() {
            f64::NAN.to_bits()
        } else {
            value.to_bits()
        };
        if self.seen.insert(key) {
            self.ordered.push(value);
        }
    }
}
thread_local! {static FULFILLED:RefCell<Fulfilled>=RefCell::default();}

#[no_mangle]
pub extern "C" fn series_union_begin() {
    FULFILLED.with_borrow_mut(|f| {
        f.seen.clear();
        f.ordered.clear();
    });
}
#[no_mangle]
pub extern "C" fn series_union_source(id: u32) {
    SERIES.with_borrow(|all| {
        if let Some(series) = all.get(&id) {
            FULFILLED.with_borrow_mut(|f| {
                for &index in &series.registered {
                    f.include(index);
                }
            });
        }
    });
}
#[no_mangle]
pub extern "C" fn series_union_extra(index: f64) {
    FULFILLED.with_borrow_mut(|f| f.include(index));
}
#[no_mangle]
pub extern "C" fn series_union_count() -> usize {
    FULFILLED.with_borrow(|f| f.ordered.len())
}
#[no_mangle]
pub extern "C" fn series_union_data() -> *const f64 {
    FULFILLED.with_borrow(|f| f.ordered.as_ptr())
}

/// Bars appended while the user is scrolled back must leave their viewport anchored.
#[no_mangle]
pub extern "C" fn series_offset_shift(
    base: f64,
    next: f64,
    old_first: f64,
    new_first: f64,
    last_visible: bool,
    replaced_space: bool,
    follow_space: bool,
    follow_new: bool,
) -> f64 {
    let follows = last_visible && (!replaced_space || follow_space) && follow_new;
    if next > base && !(old_first > new_first) && !follows {
        next - base
    } else {
        0.
    }
}
