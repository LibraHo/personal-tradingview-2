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

/// A drag can cross the cell boundary or finish after settings changed.
/// Always release a captured scale, but never end an unrelated gesture.
#[no_mangle]
pub extern "C" fn axis_input(
    event: u32,
    dragging: bool,
    enabled: bool,
    empty: bool,
    relative: bool,
    reset: bool,
) -> u32 {
    match event {
        0 if enabled && !empty && !dragging => 1,
        1 if enabled && dragging => 2,
        2 if dragging => 3,
        3 if reset => 4,
        4 if enabled && !relative => 5,
        _ => 0,
    }
}

/// Keep the binding while a pane moves. A side can be visible before the
/// chart has any series, in which case no marks need to be watched yet.
#[no_mangle]
pub extern "C" fn axis_widget(visible: bool, present: bool, has_series: bool) -> u32 {
    match (visible, present) {
        (false, true) => 1,
        (false, false) => 0,
        (true, _) => (u32::from(!present) << 1) | (u32::from(has_series) << 2),
    }
}
