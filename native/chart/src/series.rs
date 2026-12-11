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
    blocks: Vec<Bounds>,
    result: [f64; 2],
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
