//! Range and gesture policies shared by primary, indicator and overlay scales.
#[no_mangle]
pub extern "C" fn axis_margin_error(top: f64, bottom: f64) -> u32 {
    if top < 0. || top > 1. {
        1
    } else if bottom < 0. || bottom > 1. {
        2
    } else if top + bottom > 1. {
        3
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn axis_gesture(
    pan: bool,
    mode: u32,
    automatic: bool,
    start: bool,
    active: bool,
    locked: bool,
) -> bool {
    let allowed = if pan {
        !automatic
    } else {
        !matches!(mode, 2 | 3)
    };
    allowed
        && if start {
            !active && !locked
        } else {
            !pan || active
        }
}

#[no_mangle]
pub extern "C" fn axis_minimum_move(mode: u32, base: f64, has_source: bool) -> f64 {
    if !has_source || matches!(mode, 2 | 3) {
        1.
    } else {
        1. / base
    }
}

#[no_mangle]
pub extern "C" fn axis_rebuild_ticks(cached: bool, was_empty: bool, empty: bool) -> bool {
    !cached || (was_empty && !empty)
}
