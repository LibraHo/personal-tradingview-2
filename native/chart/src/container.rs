//! The chart surface is measured in CSS pixels. Canvas pixel ratios belong to
//! the pane layout, so fractions from ResizeObserver never accumulate here.
use std::cell::Cell;

thread_local! {
    static SIZE: Cell<[f64;3]> = const {Cell::new([0.;3])};
    static WHEEL: Cell<[f64;2]> = const {Cell::new([0.;2])};
}

fn even(value: f64) -> f64 {
    let pixels = value.floor();
    pixels - pixels % 2.
}

/// Source 0: initial mount, 1: external resize, 2: observer, 3: option patch.
/// A zero option leaves the other dimension alone. Explicit resize accepts zero.
fn resize(
    width: f64,
    height: f64,
    previous: [f64; 2],
    source: u8,
    auto: bool,
    force: bool,
) -> [f64; 3] {
    if auto && matches!(source, 1 | 3) {
        return [0., previous[0], previous[1]];
    }
    let select = |requested: f64, current: f64| {
        if matches!(source, 0 | 3) && (requested == 0. || requested.is_nan()) {
            current
        } else {
            requested
        }
    };
    let width = select(width, previous[0]);
    let height = select(height, previous[1]);
    let action = if width < 0. {
        -1.
    } else if height < 0. {
        -2.
    } else if source != 0 && previous == [width, height] {
        0.
    } else if force || source == 2 {
        2.
    } else {
        1.
    };
    [action, even(width), even(height)]
}

#[no_mangle]
pub extern "C" fn chart_resize(
    width: f64,
    height: f64,
    old_width: f64,
    old_height: f64,
    source: u8,
    auto: bool,
    force: bool,
) -> *const f64 {
    SIZE.with(|s| {
        s.set(resize(
            width,
            height,
            [old_width, old_height],
            source,
            auto,
            force,
        ));
        s.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn chart_wheel_unit(mode: u8, windows_chromium: bool, density: f64) -> f64 {
    match mode {
        2 => 120.,
        1 => 32.,
        _ if windows_chromium => 1. / density,
        _ => 1.,
    }
}
#[no_mangle]
pub extern "C" fn chart_wheel(
    dx: f64,
    dy: f64,
    unit: f64,
    scroll: bool,
    scale: bool,
) -> *const f64 {
    let shift = if scroll { dx * unit / 100. * -80. } else { 0. };
    let zoom = if scale {
        (-dy * unit / 100.).clamp(-1., 1.)
    } else {
        0.
    };
    WHEEL.with(|values| {
        values.set([shift, zoom]);
        values.as_ptr().cast()
    })
}

/// Option categories with side effects outside the model itself.
#[no_mangle]
pub extern "C" fn chart_surface_actions(
    active: bool,
    auto: i32,
    sized: bool,
    old_wheel: bool,
    new_wheel: bool,
    panes: bool,
) -> u32 {
    let mut flags = 0;
    if active && auto == 0 {
        flags |= 1;
    }
    if !active && auto == 1 {
        flags |= 2;
    }
    if sized && (auto == 0 || (!active && auto < 0)) {
        flags |= 4;
    }
    if old_wheel != new_wheel {
        flags |= 8;
    }
    if panes {
        flags |= 16;
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_between_automatic_and_manual_size() {
        assert_eq!(
            resize(0., 115.5, [221.5, 150.], 0, true, false),
            [1., 220., 114.]
        );
        assert_eq!(
            resize(42., 32., [220., 114.], 1, true, true),
            [0., 220., 114.]
        );
        assert_eq!(
            resize(221.8, 148., [220., 114.], 2, true, false),
            [2., 220., 148.]
        );
        assert_eq!(
            resize(401., 0., [220., 148.], 3, false, false),
            [1., 400., 148.]
        );
        assert_eq!(resize(-1., 0., [220., 148.], 1, false, false)[0], -1.);
        assert_eq!(chart_surface_actions(true, 0, true, true, false, false), 13);
        assert_eq!(chart_surface_actions(true, -1, true, true, true, false), 0);
        assert_eq!(chart_surface_actions(false, 1, true, true, true, true), 18);
    }
}

const CHART_DEFAULTS: &[u8] = include_bytes!("chart_defaults.json");
#[no_mangle]
pub extern "C" fn chart_defaults() -> *const u8 {
    CHART_DEFAULTS.as_ptr()
}

#[no_mangle]
pub extern "C" fn chart_defaults_size() -> usize {
    CHART_DEFAULTS.len()
}
