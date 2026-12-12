//! Browser gesture recognition. A pointer remains owned by its first drag
//! target until release, even if it reverses or returns to the origin.
const WAIT: u32 = 0;
const CHART: u32 = 1;
const PAGE: u32 = 2;

#[no_mangle]
pub extern "C" fn chart_drag_target(
    state: u32,
    dx: f64,
    dy: f64,
    touch: bool,
    page_x: bool,
    page_y: bool,
) -> u32 {
    if state != WAIT {
        return state;
    }
    let (x, y) = (dx.abs(), dy.abs());
    if x + y < 5. {
        return WAIT;
    }
    if touch && if x * 0.5 > y { page_x } else { page_y } {
        PAGE
    } else {
        CHART
    }
}

/// 0 = no click, 1 = first click, 2 = confirmed double click.
#[no_mangle]
pub extern "C" fn chart_click_kind(
    touch: bool,
    cancelled: bool,
    age: f64,
    dx: f64,
    dy: f64,
) -> u32 {
    if cancelled {
        return 0;
    }
    if !(0.0..500.0).contains(&age) {
        return 1;
    }
    if dx.abs() + dy.abs() < if touch { 30. } else { 5. } {
        2
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn chart_pinch_distance(dx: f64, dy: f64) -> f64 {
    (dx * dx + dy * dy).sqrt()
}

#[no_mangle]
pub extern "C" fn chart_pinch_delta(previous: f64, current: f64) -> f64 {
    (current - previous) * 5.
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_owns_the_pointer_until_release() {
        assert_eq!(chart_drag_target(WAIT, 2., 2., true, true, false), WAIT);
        assert_eq!(chart_drag_target(WAIT, 5., 0., true, true, false), PAGE);
        assert_eq!(chart_drag_target(WAIT, 6., 3., true, true, false), CHART);
        assert_eq!(chart_drag_target(CHART, 0., 0., true, true, true), CHART);
        assert_eq!(chart_drag_target(WAIT, 5., 0., false, true, true), CHART);
    }
    #[test]
    fn clicks_and_taps_have_separate_tolerance() {
        assert_eq!(chart_click_kind(false, false, 30., 3., 2.), 0);
        assert_eq!(chart_click_kind(true, false, 30., 3., 2.), 2);
        assert_eq!(chart_click_kind(true, false, 500., 0., 0.), 1);
        assert_eq!(chart_click_kind(false, true, 20., 0., 0.), 0);
    }
}
