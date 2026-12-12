//! Touch tracking modes used by the main chart and secondary panes.
const NOTHING: u32 = 0;
const START_TRACKING: u32 = 1;
const REANCHOR: u32 = 2;
const SCROLL: u32 = 3;
const MOVE_CROSSHAIR: u32 = 4;
const EXIT: u32 = 5;

#[no_mangle]
pub extern "C" fn pane_touch_action(
    event: u32,
    attached: bool,
    tracking: bool,
    visible: bool,
    exit: bool,
    on_end: bool,
) -> u32 {
    match event {
        0 if !tracking => START_TRACKING,     // long tap
        1 if tracking && visible => REANCHOR, // touch start
        2 if attached && tracking => MOVE_CROSSHAIR,
        2 if attached => SCROLL,
        3 if exit || on_end => EXIT,
        _ => NOTHING,
    }
}

#[no_mangle]
pub extern "C" fn pane_track_coordinate(original: f64, anchor: f64, current: f64) -> f64 {
    original + (current - anchor)
}

#[no_mangle]
pub extern "C" fn pane_crosshair_coordinate(value: f64, size: f64) -> f64 {
    if size.is_nan() || value.is_nan() {
        return f64::NAN;
    }
    value.min(size - 1.).max(0.) + 0.
}

#[no_mangle]
pub extern "C" fn pane_prevent_scroll(touch: bool, long_tap: bool, tracking: bool) -> bool {
    (touch && long_tap) || tracking
}

/// Order is significant. Mouse input leaves touch tracking, updates scroll
/// before projecting the cursor, then publishes clicks at the new location.
#[no_mangle]
pub extern "C" fn pane_pointer_actions(event: u32, attached: bool) -> u32 {
    if !attached {
        return 0;
    }
    const MOUSE: u32 = 1;
    const PRESS: u32 = 2;
    const DRAG: u32 = 4;
    const RELEASE: u32 = 8;
    const PROJECT: u32 = 16;
    const CLEAR: u32 = 32;
    const CLICK: u32 = 64;
    const DOUBLE: u32 = 128;
    match event {
        0 | 1 => MOUSE | PROJECT,
        2 => MOUSE | PRESS | PROJECT,
        3 => MOUSE | DRAG | PROJECT,
        4 => MOUSE | RELEASE,
        5 => MOUSE | CLEAR,
        6 => MOUSE | PROJECT | CLICK,
        7 => CLICK,
        8 | 9 => DOUBLE,
        _ => 0,
    }
}
