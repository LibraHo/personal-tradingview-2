//! Canvas-independent layer plans. Read-only programs can be reused even when a
//! primitive synchronously paints another chart using the same WASM instance.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Debug)]
enum Op {
    End = 0,
    Scales,
    PriceAxes,
    Align,
    Base,
    Bottom,
    Grid,
    Sources,
    Labels,
    Overlay,
    Cursor,
    Top,
    Ticks,
    Corners,
}
use Op::*;

const PANE: &[Op] = &[
    Scales, PriceAxes, Base, Bottom, Grid, Sources, Labels, Overlay, Cursor, Top, Labels, End,
];
const PANE_CURSOR: &[Op] = &[PriceAxes, Overlay, Cursor, Top, Labels, End];
const PRICE: &[Op] = &[
    Align, Base, Bottom, Ticks, Sources, Labels, Overlay, Cursor, Top, End,
];
const TIME: &[Op] = &[
    Base, Bottom, Ticks, Sources, Corners, Overlay, Cursor, Top, End,
];
const AXIS_CURSOR: &[Op] = &[Overlay, Cursor, Top, End];

fn program(surface: u32, level: u32) -> &'static [Op] {
    match (surface, level) {
        (_, 0) => &[End],
        (0, 1) => PANE_CURSOR,
        (0, _) => PANE,
        (1 | 2, 1) => AXIS_CURSOR,
        (1, _) => PRICE,
        (2, _) => TIME,
        _ => &[End],
    }
}

#[no_mangle]
pub extern "C" fn paint_layers(surface: u32, level: u32) -> *const u8 {
    program(surface, level).as_ptr().cast()
}

// Draw every background before the first foreground. A promoted series may
// keep some views in its normal stack and move only its selected views on top.
#[no_mangle]
pub extern "C" fn paint_sources(step: usize, split: bool) -> u32 {
    match step {
        0 => 1, // primitive backgrounds
        1 => 2, // series backgrounds
        2 => 3, // primitive foregrounds
        3 => 4, // series foregrounds
        4 if split => 5,
        5 if split => 6,
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn paint_split(normal: bool, enabled: bool, member: bool) -> bool {
    normal && enabled && member
}

#[no_mangle]
pub extern "C" fn paint_corner(level: u32, dirty: bool, width: f64, height: f64) -> bool {
    (level >= 3 || dirty) && width > 0. && height > 0.
}

#[no_mangle]
pub extern "C" fn paint_border(thickness: f64, ratio: f64, minimum: bool) -> f64 {
    (thickness * ratio)
        .floor()
        .max(if minimum { 1. } else { 0. })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_pass_keeps_the_base_bitmap() {
        for surface in 0..3 {
            assert_eq!(program(surface, 0), [End]);
            let full = program(surface, 3);
            let cursor = program(surface, 1);
            assert!(!cursor.contains(&Base));
            assert!(full.ends_with(&cursor[usize::from(surface == 0)..]));
        }
    }

    #[test]
    fn promotion_only_adds_a_final_pair_of_passes() {
        let steps = |split| {
            (0..7)
                .map(|i| paint_sources(i, split))
                .take_while(|&op| op != 0)
                .collect::<Vec<_>>()
        };
        assert_eq!(steps(false), [1, 2, 3, 4]);
        assert_eq!(steps(true), [1, 2, 3, 4, 5, 6]);
        assert!(!paint_split(true, true, false));
        assert!(!paint_split(false, true, true));
    }
}

// Ordered commands per series pass, packed low nibble first. Returning the plan
// by value keeps it valid when an overlay mutates the chart during a callback.
#[repr(u32)]
#[derive(Clone, Copy)]
enum SeriesView {
    Baseline = 1,
    Data,
    LastPrice,
    Levels,
    Overlay,
    NormalData,
    RaisedData,
    PriceLabel,
    LevelLabels,
    Animation,
}

#[no_mangle]
pub extern "C" fn series_layers(pass: u32, separate_scale: bool) -> u32 {
    use SeriesView::*;
    let views: &[SeriesView] = match pass {
        0 => &[Overlay],
        1 => &[Baseline, Data, LastPrice, Levels, Overlay],
        2 => &[Overlay, Animation],
        3 => &[Baseline, NormalData, Overlay],
        4 => &[RaisedData, LastPrice, Levels],
        5 => &[PriceLabel, LevelLabels],
        _ => &[],
    };
    views.iter().rev().fold(0, |plan, &view| {
        if separate_scale && matches!(view, Baseline) {
            plan
        } else {
            (plan << 4) | view as u32
        }
    })
}
