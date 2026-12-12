//! Color roles used by a plot row, the paint result and the series options.
//! Each style entry is (output, row override, default when up, default when down).
#[repr(u8)]
#[derive(Clone, Copy)]
enum Field {
    Color,
    BorderColor,
    WickColor,
    LineColor,
    TopColor,
    BottomColor,
    TopLineColor,
    BottomLineColor,
    TopFillColor1,
    TopFillColor2,
    BottomFillColor1,
    BottomFillColor2,
    BarColor,
    BarBorderColor,
    BarWickColor,
    UpColor,
    DownColor,
    BorderUpColor,
    BorderDownColor,
    WickUpColor,
    WickDownColor,
    Absent,
}
use Field::*;

type Rule = [Field; 4];
const fn paint(output: Field, color: Field) -> Rule {
    [output, color, color, color]
}
static SCALAR: [Rule; 1] = [paint(BarColor, Color)];
static LINE: [Rule; 2] = [paint(BarColor, Color), paint(LineColor, Color)];
static CANDLE: [Rule; 3] = [
    [BarColor, Color, UpColor, DownColor],
    [BarBorderColor, BorderColor, BorderUpColor, BorderDownColor],
    [BarWickColor, WickColor, WickUpColor, WickDownColor],
];
static AREA: [Rule; 4] = [
    paint(BarColor, LineColor),
    paint(LineColor, LineColor),
    paint(TopColor, TopColor),
    paint(BottomColor, BottomColor),
];
static BASELINE: [Rule; 7] = [
    [BarColor, Absent, TopLineColor, BottomLineColor],
    paint(TopLineColor, TopLineColor),
    paint(BottomLineColor, BottomLineColor),
    paint(TopFillColor1, TopFillColor1),
    paint(TopFillColor2, TopFillColor2),
    paint(BottomFillColor1, BottomFillColor1),
    paint(BottomFillColor2, BottomFillColor2),
];
fn rules(kind: u8) -> &'static [Rule] {
    match kind {
        0 => &LINE,
        1 | 6 => &SCALAR,
        2 => &CANDLE[..1],
        3 => &CANDLE,
        4 => &AREA,
        5 => &BASELINE,
        _ => &[],
    }
}
#[no_mangle]
pub extern "C" fn series_style_rules(kind: u8) -> *const u8 {
    rules(kind).as_ptr().cast()
}
#[no_mangle]
pub extern "C" fn series_style_count(kind: u8) -> usize {
    rules(kind).len()
}
#[no_mangle]
pub extern "C" fn series_style_direction(kind: u8, open: f64, close: f64, baseline: f64) -> bool {
    match kind {
        2 | 3 => close >= open,
        5 => close >= baseline,
        _ => true,
    }
}

// Public option fields follow Lightweight Charts 5.2.1 (TradingView, Apache-2.0).
// The chart crate owns the defaults used by both market and study plots.
const PRESETS: &[u8] = include_bytes!("series_presets.json");

#[no_mangle]
pub extern "C" fn series_presets() -> *const u8 {
    PRESETS.as_ptr()
}
#[no_mangle]
pub extern "C" fn series_presets_size() -> usize {
    PRESETS.len()
}

#[no_mangle]
pub extern "C" fn series_marker_radius(visible: bool, explicit: f64, width: f64) -> f64 {
    if !visible {
        0.
    } else if explicit.is_nan() || explicit == 0. {
        width * 0.5 + 2.
    } else {
        explicit
    }
}

thread_local! {static DASH:std::cell::Cell<[f64;2]>=const {std::cell::Cell::new([0.;2])};}
#[no_mangle]
pub extern "C" fn series_line_dash(style: u32, width: f64) -> *const f64 {
    let pattern = match style {
        1 => [width, width],
        2 => [width * 2., width * 2.],
        3 => [width * 6., width * 6.],
        4 => [width, width * 4.],
        _ => return std::ptr::null(),
    };
    DASH.with(|dash| {
        dash.set(pattern);
        dash.as_ptr().cast()
    })
}
