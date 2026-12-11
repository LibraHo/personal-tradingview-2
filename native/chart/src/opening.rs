//! Clip the confirmed opening range to the visible portion of its trading day.
use std::cell::RefCell;

thread_local! { static BOUNDS:RefCell<[f64;2]>=const{RefCell::new([0.0;2])}; }

#[no_mangle]
pub extern "C" fn opening_bounds(start: f64, end: f64, width: f64) -> *const f64 {
    let left = start.max(0.0);
    let right = end.min(width);
    if right <= left {
        return std::ptr::null();
    }
    BOUNDS.with_borrow_mut(|out| {
        *out = [left, right];
        out.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn opening_label(left: f64, right: f64, y: f64, height: f64, high: bool) -> f64 {
    if right - left <= 90.0 {
        return f64::NAN;
    }
    let offset = if high { -5.0 } else { 14.0 };
    (y + offset).min(height - 3.0).max(12.0)
}
