//! Main-chart crosshair state. Each chart owns a separate WASM timeline instance.
use std::cell::RefCell;

const X: usize = 0;
const Y: usize = 1;
const PRICE: usize = 2;
const INDEX: usize = 3;
const ORIGIN_X: usize = 4;
const ORIGIN_Y: usize = 5;
const VISIBLE: usize = 6;
const SUBSCRIBED: usize = 7;
struct Cursor {
    slots: [f64; 8],
}
impl Default for Cursor {
    fn default() -> Self {
        Self {
            slots: [f64::NAN, f64::NAN, f64::NAN, 0., f64::NAN, f64::NAN, 0., 0.],
        }
    }
}
thread_local! {static STATE:RefCell<Cursor>=RefCell::default();}

#[no_mangle]
pub extern "C" fn cursor_value(slot: usize) -> f64 {
    STATE.with_borrow(|s| s.slots[slot])
}
#[no_mangle]
pub extern "C" fn cursor_assign(slot: usize, value: f64) {
    STATE.with_borrow_mut(|s| s.slots[slot] = value)
}
#[no_mangle]
pub extern "C" fn cursor_origin(x: f64, y: f64) {
    STATE.with_borrow_mut(|s| {
        s.slots[ORIGIN_X] = x;
        s.slots[ORIGIN_Y] = y
    })
}
#[no_mangle]
pub extern "C" fn cursor_show() {
    STATE.with_borrow_mut(|s| {
        s.slots[VISIBLE] = 1.;
        s.slots[SUBSCRIBED] = 1.
    })
}
#[no_mangle]
pub extern "C" fn cursor_clear(last: f64) {
    STATE.with_borrow_mut(|s| {
        let subscribed = s.slots[SUBSCRIBED];
        *s = Cursor::default();
        s.slots[INDEX] = last;
        s.slots[SUBSCRIBED] = subscribed;
    })
}
#[no_mangle]
pub extern "C" fn cursor_changed(x: f64, y: f64, index: f64, price: f64, same_pane: bool) -> bool {
    STATE.with_borrow(|s| {
        !same_pane
            || s.slots[X] != x
            || s.slots[Y] != y
            || s.slots[INDEX] != index
            || s.slots[PRICE] != price
    })
}
#[no_mangle]
pub extern "C" fn cursor_bound(best: f64, candidate: f64, left: bool) -> f64 {
    if best.is_nan()
        || (if left {
            candidate > best
        } else {
            candidate < best
        })
    {
        candidate
    } else {
        best
    }
}
// Match the native time-axis pixel distances, including the left tie-break and unprojectable coordinates.
#[no_mangle]
pub extern "C" fn cursor_side(
    x: f64,
    left_x: f64,
    right_x: f64,
    has_left: bool,
    has_right: bool,
) -> i32 {
    let dl = (x - left_x).abs();
    let dr = (x - right_x).abs();
    if has_left && dl.is_nan() || has_right && dr.is_nan() {
        return -1;
    }
    if has_left && (!has_right || dl <= dr) {
        0
    } else if has_right {
        1
    } else {
        -1
    }
}

/// Line visibility and label visibility are independent. For a secondary
/// price axis the same pixel must be converted using that axis's first value.
#[no_mangle]
pub extern "C" fn cursor_badge(mode: u32, label: bool, owner: bool, secondary: bool) -> u32 {
    STATE.with_borrow(|state| {
        if state.slots[VISIBLE] == 0. || mode == 2 || !label || !owner {
            return 0;
        }
        if secondary {
            2
        } else {
            1
        }
    })
}

#[no_mangle]
pub extern "C" fn price_axis_padding(font: f64, side: u32) -> f64 {
    match side {
        0 => font * (2.5 / 12.),
        1 => font / 12. * 5.,
        _ => font * (2. / 12.),
    }
}
