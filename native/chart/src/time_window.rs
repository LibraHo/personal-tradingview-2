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

// Keep the order of operations used by the pointer and public time-scale
// commands. Spacing must be bounded before the pixel offset is converted.
#[no_mangle]
pub extern "C" fn time_window_limit(value: f64, lower: f64, upper: f64) -> f64 {
    let bounded = if value < lower { lower } else { value };
    if bounded > upper {
        upper
    } else {
        bounded
    }
}

#[no_mangle]
pub extern "C" fn time_window_zoom(spacing: f64, scale: f64) -> f64 {
    spacing + scale * (spacing / 10.)
}

#[no_mangle]
pub extern "C" fn time_window_reanchor(offset: f64, before: f64, after: f64) -> f64 {
    offset + (before - after)
}

#[no_mangle]
pub extern "C" fn time_pixel_offset(offset: f64, old: f64, new: f64) -> f64 {
    if old == 0. {
        offset
    } else {
        offset * old / new
    }
}

#[no_mangle]
pub extern "C" fn time_window_fix_left(offset: f64, left: f64) -> f64 {
    if left < 0. {
        offset - left - 1.
    } else {
        offset
    }
}

#[no_mangle]
pub extern "C" fn time_conflation_factor(spacing: f64, ratio: f64, threshold: f64) -> u32 {
    let limit = (1. / ratio) * threshold;
    let mut factor = 1;
    while factor < 512 && limit / spacing >= (factor * 2) as f64 {
        factor *= 2;
    }
    factor
}

/// Count supported powers of two including the ungrouped series. At the
/// exact threshold there is no smaller spacing available for the next level.
#[no_mangle]
pub extern "C" fn time_conflation_levels(min_spacing: f64, ratio: f64) -> u32 {
    let mut count = 1;
    while count < 10 && min_spacing < (1. / ratio) / (1u32 << count) as f64 {
        count += 1;
    }
    count
}
