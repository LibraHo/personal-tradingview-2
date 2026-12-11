//! Visible logical and integer bar ranges for the main chart's time scale.
use std::cell::RefCell;

thread_local! {
    static WINDOW: RefCell<[f64; 4]> = const { RefCell::new([0.; 4]) };
}

#[no_mangle]
pub extern "C" fn time_window_bounds(
    width: f64,
    spacing: f64,
    offset: f64,
    base: f64,
) -> *const f64 {
    let right = offset + base;
    let left = right - width / spacing + 1.;
    WINDOW.with_borrow_mut(|output| {
        *output = [left, right, left.floor(), right.ceil()];
        output.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn time_range_spacing(width: f64, pixel_offset: f64, count: f64) -> f64 {
    (width - pixel_offset) / count
}

#[no_mangle]
pub extern "C" fn time_range_offset(pixel_offset: f64, spacing: f64, configured: f64) -> f64 {
    if pixel_offset == 0. {
        configured
    } else {
        pixel_offset / spacing
    }
}

#[no_mangle]
pub extern "C" fn time_window_resize(
    old_width: f64,
    width: f64,
    spacing: f64,
    offset: f64,
    lock_range: bool,
    anchored_left: bool,
) -> *const f64 {
    let spacing = if lock_range && old_width != 0. {
        spacing * width / old_width
    } else {
        spacing
    };
    let offset = if anchored_left {
        let distance = (old_width - width) / spacing;
        let low = distance.floor();
        let rounded = if distance - low >= 0.5 { low + 1. } else { low };
        offset - (rounded + 1.)
    } else {
        offset
    };
    WINDOW.with_borrow_mut(|output| {
        output[0] = spacing;
        output[1] = offset;
        output.as_ptr()
    })
}
