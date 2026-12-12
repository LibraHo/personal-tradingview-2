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
    scale_range: [f64; 3],
    price_rows: [u32; 2],
    logical_range: [f64; 4],
    window: [u32; 4],
    hits: Hits,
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

// The browser supplies series handles in pane-independent chart order. Resolve
// one logical timestamp against all sparse rows before dispatching any plugin.
thread_local! {
    static EVENT_ROWS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn series_event_handles(count: usize) -> *mut i32 {
    EVENT_ROWS.with_borrow_mut(|indices| {
        indices.resize(count, -1);
        indices.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn series_event_rows(index: f64) {
    EVENT_ROWS.with_borrow_mut(|indices| {
        SERIES.with_borrow(|all| {
            for handle in indices {
                *handle = all
                    .get(&(*handle as u32))
                    .map_or(-1, |series| series.search(index, 0));
            }
        })
    });
}

/// Low byte selects the event source, high byte the hit object. A custom
/// series with no external object id is a series hit, not a custom object.
#[no_mangle]
pub extern "C" fn chart_event_target(kind: u32, pane: bool, identified: bool) -> u32 {
    let source = if pane {
        2
    } else if matches!(kind, 3 | 4) {
        1
    } else {
        0
    };
    let object = match kind {
        1 if identified => 1,
        2..=4 => kind,
        _ => 0,
    };
    source | (object << 8)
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

/// Output offsets are relative to the sparse series, not the chart's dense
/// time axis. Histograms read both neighbours for pixel rounding. A line
/// draws those neighbours too and retains control points for curved segments.
#[no_mangle]
pub extern "C" fn series_pane_window(id: u32, left: f64, right: f64, kind: u32) -> *const u32 {
    SERIES.with_borrow_mut(|all| {
        let Some(series) = all.get_mut(&id) else {
            return std::ptr::null();
        };
        let rows = &series.rows;
        if rows.is_empty() || left > right {
            return std::ptr::null();
        }
        let from = rows.partition_point(|r| r[0] < left);
        let to = rows.partition_point(|r| r[0] <= right);
        let extra_left = usize::from(kind != 0 && from > 0 && from < rows.len());
        let extra_right = usize::from(kind != 0 && to > 0 && to < rows.len());
        let start = from - extra_left;
        let end = to + extra_right;
        let (visible_from, visible_to) = if kind == 2 { (start, end) } else { (from, to) };
        series.window = [
            start as u32,
            end as u32,
            (visible_from - start) as u32,
            (visible_to - start) as u32,
        ];
        series.window.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn series_line_price(high: f64, low: f64, close: f64, aggregated: bool) -> f64 {
    if !aggregated {
        close
    } else if (high - close).abs() > (low - close).abs() {
        high
    } else {
        low
    }
}

#[derive(Default)]
struct Hits {
    // time slot, x, projected high, projected low
    slots: Vec<[f64; 4]>,
    candidates: [u32; 2],
    line: [f64; 2],
    projected: Vec<[f64; 2]>,
    controls: [[f64; 2]; 2],
}

#[no_mangle]
pub extern "C" fn pane_hit_slots(id: u32, size: usize) -> *mut f64 {
    SERIES.with_borrow_mut(|all| {
        let h = &mut all.entry(id).or_default().hits;
        h.slots.resize(size, [0.; 4]);
        h.slots.as_mut_ptr().cast()
    })
}

/// A curved segment at the viewport edge uses its neighbouring sample's
/// most recent projection. A never-projected sample has no coordinates yet.
#[no_mangle]
pub extern "C" fn pane_line_controls(
    id: u32,
    start: usize,
    count: usize,
    reset: bool,
) -> *const f64 {
    SERIES.with_borrow_mut(|all| {
        let h = &mut all.entry(id).or_default().hits;
        let end = start.saturating_add(h.slots.len());
        if h.slots.is_empty() || end > count {
            return std::ptr::null();
        }
        if reset {
            h.projected.clear();
        }
        h.projected.resize(count, [f64::NAN; 2]);
        for (point, sample) in h.projected[start..end].iter_mut().zip(&h.slots) {
            *point = [sample[1], sample[2]];
        }
        h.controls = [
            h.projected[start.saturating_sub(1)],
            h.projected[end.min(count - 1)],
        ];
        h.controls.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn pane_line_hit(
    id: u32,
    x: f64,
    y: f64,
    spacing: f64,
    width: f64,
    marker: f64,
    tolerance: f64,
    line_type: i32,
) -> *const f64 {
    SERIES.with_borrow_mut(|all| {
        let Some(series) = all.get_mut(&id) else {
            return std::ptr::null();
        };
        let h = &mut series.hits;
        let Some((distance, point)) = crate::line::hit_visible(
            &h.slots, h.controls, x, y, spacing, width, marker, tolerance, line_type,
        ) else {
            return std::ptr::null();
        };
        h.line = [distance, if point { 2. } else { 1. }];
        h.line.as_ptr()
    })
}

/// Find candidates before asking the host for any vertical coordinates.
#[no_mangle]
pub extern "C" fn pane_hit_candidates(id: u32, x: f64, spacing: f64, tolerance: f64) -> *const u32 {
    SERIES.with_borrow_mut(|all| {
        let h = &mut all.entry(id).or_default().hits;
        let radius = spacing * 0.5 + tolerance;
        let from = h.slots.partition_point(|slot| slot[1] < x - radius);
        let to = h.slots.partition_point(|slot| slot[1] <= x + radius);
        h.candidates = [from as u32, to as u32];
        h.candidates.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn pane_range_distance(
    id: u32,
    x: f64,
    y: f64,
    spacing: f64,
    tolerance: f64,
) -> f64 {
    SERIES.with_borrow(|all| {
        let Some(series) = all.get(&id) else {
            return f64::INFINITY;
        };
        let h = &series.hits;
        let mut best = f64::INFINITY;
        let [from, to] = h.candidates;
        for i in from as usize..(to as usize).min(h.slots.len()) {
            let [index, center, a, b] = h.slots[i];
            let left = if i > 0 && h.slots[i - 1][0] == index - 1. {
                (h.slots[i - 1][1] + center) * 0.5
            } else {
                center - spacing * 0.5
            };
            let right = if i + 1 < h.slots.len() && h.slots[i + 1][0] == index + 1. {
                (h.slots[i + 1][1] + center) * 0.5
            } else {
                center + spacing * 0.5
            };
            if x < left - tolerance || x > right + tolerance || a.is_nan() || b.is_nan() {
                continue;
            }
            let top = a.min(b);
            let bottom = a.max(b);
            if y >= top && y <= bottom {
                return 0.;
            }
            if y >= top - tolerance && y <= bottom + tolerance {
                best = best.min((y - top).abs().min((y - bottom).abs()));
            }
        }
        best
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

/// Resolve a series before invoking overlay providers. A null pointer means
/// no callbacks are eligible. A non-null empty range still accepts overlays.
#[no_mangle]
pub extern "C" fn series_auto_range(
    id: u32,
    start: f64,
    end: f64,
    kind: u32,
    base: f64,
) -> *const f64 {
    SERIES.with_borrow_mut(|all| {
        let Some(s) = all.get_mut(&id) else {
            return std::ptr::null();
        };
        if s.rows.is_empty() || start.fract() != 0.0 || end.fract() != 0.0 {
            return std::ptr::null();
        }
        // OHLC and custom price builders use low/high. Scalar plots use close.
        let columns = if kind == 0 { 0b0110 } else { 0b1000 };
        let empty = s.extent(start, end, columns).is_null();
        let [lo, hi] = s.result;
        let merge = crate::autoscale::price_range_merge;
        s.scale_range = match (kind, empty) {
            (2, true) => [1., base, base],
            (2, false) => [1., merge(lo, base, true), merge(hi, base, false)],
            (_, true) => [0.; 3],
            (_, false) => [1., lo, hi],
        };
        s.scale_range.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn series_drop(id: u32) {
    SERIES.with_borrow_mut(|all| all.remove(&id));
}

/// Host operations run in low-nibble-first order. Do not hold references to
/// the series across these operations: a formatter or mouse listener can
/// synchronously enqueue another edit.
#[no_mangle]
pub extern "C" fn series_source_actions(
    data: bool,
    move_scale: bool,
    visibility: bool,
    format: bool,
    threshold: bool,
) -> u32 {
    const MOVE: u32 = 1;
    const VISIBLE: u32 = 2;
    const MERGE: u32 = 3;
    const REFORMAT: u32 = 4;
    const FULL: u32 = 5;
    const UPDATE: u32 = 6;
    const CURSOR: u32 = 7;
    const LIGHT: u32 = 8;
    const OPTIONS: u32 = 9;
    const ASSIGN: u32 = 10;
    const RECALCULATE: u32 = 11;
    if data {
        return ASSIGN | RECALCULATE << 4 | UPDATE << 8 | CURSOR << 12 | LIGHT << 16;
    }
    let mut plan = UPDATE | CURSOR << 4 | OPTIONS << 8;
    if format {
        plan = REFORMAT | FULL << 4 | plan << 8;
    }
    // A full layout already includes the light redraw.
    if threshold && !format {
        plan = LIGHT | plan << 4;
    }
    plan = MERGE | plan << 4;
    if visibility {
        plan = VISIBLE | plan << 4;
    }
    if move_scale {
        plan = MOVE | plan << 4;
    }
    plan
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
/// Preserve the left-first tie break and stop at the first out-of-range
/// probe, including the boundary behavior of a chart containing one bar.
#[no_mangle]
pub extern "C" fn series_union_nearest(index: f64, count: usize) -> f64 {
    if count < 2 || !index.is_finite() {
        return index;
    }
    FULFILLED.with_borrow(|f| {
        let present = |i: f64| f.seen.contains(&if i == 0. { 0 } else { i.to_bits() });
        if present(index) {
            return index;
        }
        for step in 1..=count {
            for candidate in [index - step as f64, index + step as f64] {
                if present(candidate) {
                    return candidate;
                }
                if candidate < 0. || candidate >= count as f64 {
                    return index;
                }
            }
        }
        index
    })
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

#[cfg(test)]
mod pane_tests {
    use super::*;

    #[test]
    fn sparse_window_separates_histogram_neighbours_from_visible_bars() {
        let mut series = Series::default();
        series.rows = [1., 4., 8., 13.].map(|i| [i, 0., 0., 0., 0.]).to_vec();
        SERIES.with_borrow_mut(|all| all.insert(77, series));
        for (kind, expected) in [(0, [1, 3, 0, 2]), (1, [0, 4, 1, 3]), (2, [0, 4, 0, 4])] {
            series_pane_window(77, 4., 9., kind);
            SERIES.with_borrow(|all| assert_eq!(all[&77].window, expected));
        }
        series_pane_window(77, 5., 7., 2);
        SERIES.with_borrow(|all| assert_eq!(all[&77].window, [1, 3, 0, 2]));
        series_drop(77);
    }

    #[test]
    fn projected_hits_are_isolated_across_panes() {
        SERIES.with_borrow_mut(|all| {
            all.entry(51).or_default().hits.slots = vec![[1., 10., 30., 40.], [3., 30., 50., 10.]];
            all.entry(52).or_default().hits.slots = vec![[1., 10., 70., 0.], [2., 20., 60., 0.]];
        });
        pane_hit_candidates(51, 30., 10., 2.);
        assert!(!pane_line_hit(52, 15., 65., 10., 1., 0., 1., 0).is_null());
        assert_eq!(pane_range_distance(51, 30., 51., 10., 2.), 1.);
        pane_hit_candidates(51, 20., 10., 2.);
        assert!(pane_range_distance(51, 20., 30., 10., 2.).is_infinite());
        assert!(!pane_line_hit(52, 10., 70., 10., 1., 3., 1., 0).is_null());
        SERIES.with_borrow(|all| assert_eq!(all[&52].hits.line, [0., 2.]));
        series_drop(51);
        series_drop(52);
    }
}
