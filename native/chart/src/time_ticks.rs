//! UTC time-axis boundaries and emphasis from Lightweight Charts v5.2.1.
//! Copyright (c) 2026 TradingView, Inc. Apache-2.0.
use std::cell::RefCell;

// Gregorian civil year and month of a day relative to 1970-01-01. Shift
// January and February to the end of the leap-year cycle before decomposing.
pub(super) fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day = z.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36524 - day / 146096) / 365;
    let doy = day - (365 * year + year / 4 - year / 100);
    let m = (5 * doy + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (
        era * 400 + year + i64::from(month <= 2),
        month,
        doy - (153 * m + 2) / 5 + 1,
    )
}

fn year_month(days: i64) -> (i64, i64) {
    let (year, month, _) = civil(days);
    (year, month)
}

pub(super) fn milliseconds(seconds: f64) -> Option<i64> {
    let ms = seconds * 1000.0;
    (ms.abs() <= 8_640_000_000_000_000.0).then_some(ms as i64)
}

fn weight(previous: f64, current: f64) -> u8 {
    let (Some(a), Some(b)) = (milliseconds(previous), milliseconds(current)) else {
        return 70;
    };
    let (ad, bd) = (a.div_euclid(86_400_000), b.div_euclid(86_400_000));
    if ad != bd {
        let (ay, am) = year_month(ad);
        let (by, bm) = year_month(bd);
        return if ay != by {
            70
        } else if am != bm {
            60
        } else {
            50
        };
    }
    for (period, w) in [
        (43_200_000, 33),
        (21_600_000, 32),
        (10_800_000, 31),
        (3_600_000, 30),
        (1_800_000, 22),
        (300_000, 21),
        (60_000, 20),
        (1_000, 10),
    ] {
        if a.div_euclid(period) != b.div_euclid(period) {
            return w;
        }
    }
    0
}

#[derive(Default)]
struct Ticks {
    times: Vec<f64>,
    weights: Vec<u8>,
}
pub(crate) fn fill_weights(mut previous: Option<f64>, times: &[f64], weights: &mut [u8]) {
    let first = previous.is_none();
    let mut total = 0.0;
    for (&t, out) in times.iter().zip(weights.iter_mut()) {
        *out = previous.map_or(0, |p| weight(p, t));
        if first {
            // In V1 timestamp zero is a falsy previous timestamp.
            if let Some(p) = previous.filter(|p| *p != 0.0) {
                total += t - p;
            }
        }
        previous = Some(t);
    }
    if first && times.len() > 1 {
        let t = times[0];
        weights[0] = weight(t - (total / (times.len() - 1) as f64).ceil(), t);
    }
}

thread_local! {static TICKS:RefCell<Ticks>=RefCell::default();}
#[no_mangle]
pub extern "C" fn tick_times(count: usize) -> *mut f64 {
    TICKS.with_borrow_mut(|s| {
        s.times.resize(count, 0.0);
        s.times.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn tick_weights(has_previous: bool, previous: f64) -> *const u8 {
    TICKS.with_borrow_mut(|s| {
        s.weights.resize(s.times.len(), 0);
        fill_weights(has_previous.then_some(previous), &s.times, &mut s.weights);
        s.weights.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn emphasized_weight(max: u8) -> u8 {
    if max > 30 && max < 50 {
        30
    } else {
        max
    }
}

// Add progressively lighter tick groups between higher-priority ticks. An
// excluded whitespace slot still terminates a uniform group, as in V1.
#[derive(Default)]
struct Candidates {
    weights: Vec<u8>,
    present: Vec<u8>,
    selected: Vec<u32>,
    next: Vec<u32>,
    groups: Vec<Vec<u32>>,
}
impl Candidates {
    fn update(&mut self, first: usize) {
        for group in &mut self.groups {
            group.truncate(group.partition_point(|&i| (i as usize) < first));
        }
        for (index, &code) in self.weights.iter().enumerate().skip(first) {
            let weight = usize::from(code);
            if self.groups.len() <= weight {
                self.groups.resize_with(weight + 1, Vec::new);
            }
            self.groups[weight].push(index as u32);
        }
    }

    fn choose(&mut self, spacing: f64, uniform: bool, check_data: bool) {
        self.selected.clear();
        for group in self.groups.iter().rev().filter(|g| !g.is_empty()) {
            self.next.clear();
            let mut cursor = 0;
            let mut left = f64::NEG_INFINITY;
            for &index in group {
                while cursor < self.selected.len() && self.selected[cursor] < index {
                    let mark = self.selected[cursor];
                    self.next.push(mark);
                    left = f64::from(mark);
                    cursor += 1;
                }
                let right = self
                    .selected
                    .get(cursor)
                    .map_or(f64::INFINITY, |&m| f64::from(m));
                let at = f64::from(index);
                if right - at >= spacing
                    && at - left >= spacing
                    && (!check_data || self.present[index as usize] != 0)
                {
                    self.next.push(index);
                    left = at;
                } else if uniform {
                    return;
                }
            }
            self.next.extend_from_slice(&self.selected[cursor..]);
            std::mem::swap(&mut self.next, &mut self.selected);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Build {
    distance: f64,
    check_data: bool,
    data_revision: f64,
}
#[derive(Default)]
struct Registry {
    labels: crate::time_label_cache::Labels,
    marks: Candidates,
    visible: Vec<[f64; 3]>,
    uniform: bool,
    cached: Option<Build>,
}
thread_local! {static REGISTRIES: RefCell<Vec<Option<Registry>>> = const {RefCell::new(Vec::new())};}

fn registry<T>(id: usize, action: impl FnOnce(&mut Registry) -> T) -> T {
    REGISTRIES.with_borrow_mut(|all| action(all[id].as_mut().unwrap()))
}
#[no_mangle]
pub extern "C" fn tick_registry_create(uniform: bool) -> usize {
    REGISTRIES.with_borrow_mut(|all| {
        let value = Some(Registry {
            uniform,
            ..Registry::default()
        });
        if let Some(id) = all.iter().position(Option::is_none) {
            all[id] = value;
            id
        } else {
            all.push(value);
            all.len() - 1
        }
    })
}
#[no_mangle]
pub extern "C" fn tick_registry_destroy(id: usize) {
    REGISTRIES.with_borrow_mut(|all| all[id] = None);
}
#[no_mangle]
pub extern "C" fn tick_registry_uniform(id: usize, uniform: bool) {
    registry(id, |r| {
        r.uniform = uniform;
        r.cached = None;
    });
}
#[no_mangle]
pub extern "C" fn tick_registry_weights(id: usize, count: usize) -> *mut u8 {
    registry(id, |r| {
        r.cached = None;
        r.marks.weights.resize(count, 0);
        r.marks.weights.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn tick_registry_update(id: usize, first: usize) {
    registry(id, |r| r.marks.update(first));
}
#[no_mangle]
pub extern "C" fn tick_registry_cached(
    id: usize,
    spacing: f64,
    width: f64,
    check_data: bool,
    data_revision: f64,
) -> bool {
    let build = Build {
        distance: (width / spacing).ceil(),
        check_data,
        data_revision,
    };
    registry(id, |r| r.cached == Some(build))
}
#[no_mangle]
pub extern "C" fn tick_registry_present(id: usize) -> *mut u8 {
    registry(id, |r| {
        r.marks.present.resize(r.marks.weights.len(), 0);
        r.marks.present.fill(0);
        r.marks.present.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn tick_registry_build(
    id: usize,
    spacing: f64,
    width: f64,
    check_data: bool,
    data_revision: f64,
) -> *const u32 {
    let build = Build {
        distance: (width / spacing).ceil(),
        check_data,
        data_revision,
    };
    registry(id, |r| {
        r.marks.choose(build.distance, r.uniform, check_data);
        r.cached = Some(build);
        r.marks.selected.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn tick_registry_count(id: usize) -> usize {
    registry(id, |r| r.marks.selected.len())
}

#[no_mangle]
pub extern "C" fn tick_label_width(font: f64, characters: f64) -> f64 {
    (font + 4.) * 5. / 8. * if characters == 0. { 8. } else { characters }
}

/// Materialize only the visible subset of the selected timestamps. Return
/// triples of logical index, CSS x position and edge-alignment flag.
#[no_mangle]
pub extern "C" fn tick_visible(
    id: usize,
    width: f64,
    spacing: f64,
    right: f64,
    first: f64,
    last: f64,
    label_width: f64,
    fix_left: bool,
    fix_right: bool,
    locked: bool,
) -> *const [f64; 3] {
    registry(id, |r| {
        let distance = (label_width / spacing + 0.5).floor();
        let low = first.max(first - distance);
        let high = last.max(last - distance);
        let begin = r.marks.selected.partition_point(|&i| f64::from(i) < low);
        let end = r.marks.selected.partition_point(|&i| f64::from(i) <= high);
        let tail = r.marks.weights.len() as f64 - 1. - distance;
        let align = locked || spacing <= label_width / 2.;
        r.visible.clear();
        for &index in &r.marks.selected[begin..end] {
            let i = f64::from(index);
            let edge =
                (i <= distance && (locked || fix_left)) || (i >= tail && (locked || fix_right));
            r.visible.push([
                i,
                crate::viewport::bar_x(width, spacing, right, i),
                u8::from(align && edge) as f64,
            ]);
        }
        r.visible.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn tick_visible_count(id: usize) -> usize {
    registry(id, |r| r.visible.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn month_and_year_boundaries() {
        assert_eq!(weight(-1.0, 0.0), 70);
        assert_eq!(weight(951_782_400.0, 951_868_800.0), 60); // leap day to March 2000
        assert_eq!(weight(0.1, 0.999), 0);
        assert_eq!(weight(0.999, 1.0), 10);
    }
    #[test]
    fn uniform_density_and_whitespace() {
        let mut s = Candidates {
            weights: vec![70, 20, 20, 60, 20, 20, 50],
            present: vec![1, 1, 0, 1, 1, 1, 1],
            ..Default::default()
        };
        s.update(0);
        s.choose(3.0, false, true);
        assert_eq!(s.selected, [0, 3, 6]);
        s.choose(1.0, false, true);
        assert_eq!(s.selected, [0, 1, 3, 4, 5, 6]);
        s.choose(1.0, true, true);
        assert_eq!(s.selected, [0, 3, 6]);
    }
}

// Bitmap ticks and clipped text on the time scale use different coordinate
// spaces. The browser supplies the measured text width for the active font.
#[no_mangle]
pub extern "C" fn time_tick_x(coord: f64, ratio: f64) -> f64 {
    (coord * ratio + 0.5).floor() - (ratio * 0.5).floor()
}

#[no_mangle]
pub extern "C" fn time_tick_width(ratio: f64) -> f64 {
    ratio.floor().max(1.0)
}

#[no_mangle]
pub extern "C" fn time_tick_height(length: f64, ratio: f64) -> f64 {
    (length * ratio + 0.5).floor()
}

#[no_mangle]
pub extern "C" fn time_label_x(coord: f64, text_width: f64, axis_width: f64) -> f64 {
    let left = (coord - text_width / 2.0).floor() + 0.5;
    if left < 0.0 {
        coord - left
    } else if left + text_width > axis_width {
        coord - (left + text_width - axis_width)
    } else {
        coord
    }
}

#[no_mangle]
pub extern "C" fn time_label_y(border: f64, length: f64, padding: f64, font: f64) -> f64 {
    border + length + padding + font / 2.0
}

// Crosshair and primitive time labels share the same half-pixel edge alignment.
// Adapted from Lightweight Charts 5.2.1, Copyright TradingView, Apache-2.0.
thread_local! {static BADGE: std::cell::RefCell<[f64;9]> = const { std::cell::RefCell::new([0.;9]) };}

#[no_mangle]
pub extern "C" fn time_badge(
    coord: f64,
    axis_width: f64,
    measured: f64,
    margin: f64,
    border: f64,
    tick: f64,
    top: f64,
    font: f64,
    bottom: f64,
    rx: f64,
    ry: f64,
) -> *const f64 {
    let width = measured + 2. * margin;
    let adjusted = time_label_x(coord, width, axis_width);
    let left = (adjusted - width / 2.).floor() + 0.5;
    let height = (border + tick + top + font + bottom).ceil();
    BADGE.with_borrow_mut(|frame| {
        *frame = [
            (left * rx + 0.5).floor(),
            ((left + width) * rx + 0.5).floor(),
            (height * ry + 0.5).floor(),
            (2. * rx + 0.5).floor(),
            time_tick_x(coord, rx),
            time_tick_width(rx),
            time_tick_height(tick, ry),
            left + margin,
            time_label_y(border, tick, top, font),
        ];
        frame.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn time_label_lookup(id: usize, weight: f64, key: f64) -> i32 {
    registry(id, |r| r.labels.lookup(weight, key))
}
#[no_mangle]
pub extern "C" fn time_label_insert(id: usize, weight: f64, key: f64) -> i32 {
    registry(id, |r| r.labels.insert(weight, key))
}
#[no_mangle]
pub extern "C" fn time_label_clear(id: usize) {
    registry(id, |r| r.labels = Default::default());
}
