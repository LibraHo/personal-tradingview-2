//! Raster rules adapted from TradingView Lightweight Charts v5.2.1.
//! Copyright (c) 2026 TradingView, Inc. Apache-2.0; see LICENSE-lightweight-charts.
//! Rasterise an OHLC bar onto an existing bitmap price/time scale. Dimensions
//! follow the V1 layout, including the narrow-bar and odd/even wick alignment.
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy, Default)]
struct Layout {
    ratio: f64,
    spacing: f64,
    width: f64,
    wick: f64,
    prev_wick: Option<f64>,
    prev_border: Option<f64>,
}
fn candle_layout(spacing: f64, ratio: f64) -> Layout {
    let wick = ratio.floor();
    let scaled = spacing * ratio;
    let mut width = if (2.5..=4.0).contains(&spacing) {
        (3.0 * ratio).floor()
    } else {
        let factor = 1.0 - 0.2 * (spacing - 4.0).max(0.0).atan() / std::f64::consts::FRAC_PI_2;
        (scaled * factor).floor().min(scaled.floor()).max(wick)
    };
    if width >= 2.0 && width % 2.0 != wick % 2.0 {
        width -= 1.0;
    }
    Layout {
        ratio,
        spacing: scaled,
        width,
        wick,
        ..Layout::default()
    }
}

#[derive(Clone, Copy)]
struct LogScale {
    digits: f64,
    offset: f64,
}

impl LogScale {
    fn new(digits: i32) -> Self {
        Self {
            digits: f64::from(digits),
            offset: 1.0 / 10_f64.powi(digits),
        }
    }

    fn value(self, price: f64) -> f64 {
        if price.abs() < 1e-15 {
            return 0.0;
        }
        ((price.abs() + self.offset).log10() + self.digits).copysign(price)
    }

    // The host chooses one of 16 offsets from the shared axis range, which
    // may include indicators. Its public range rounds log endpoints to ticks.
    // Probe three fixed prices: their distance ratio cancels viewport scale,
    // inversion and margins. Reject an unrecognisable or degenerate axis.
    fn from_axis(zero_y: f64, one_y: f64, hundred_y: f64) -> Option<Self> {
        let ratio = (hundred_y - zero_y) / (one_y - zero_y);
        (4..=19)
            .map(Self::new)
            .find(|log| (log.value(100.0) / log.value(1.0) - ratio).abs() < 1e-8)
    }
}

// Public axis conversions preserve scalar operation order, which differs from
// rendering a full OHLC batch (the latter precomputes pixels per unit).
pub(super) fn relative(price: f64, base: f64, mode: u8) -> f64 {
    if mode < 2 {
        return price;
    }
    let percent = 100.0 * (price - base) / base;
    let indexed = if mode == 3 { percent + 100.0 } else { percent };
    if base < 0.0 {
        -indexed
    } else {
        indexed
    }
}

#[no_mangle]
pub extern "C" fn axis_project(
    price: f64,
    base: f64,
    mode: u8,
    raw: bool,
    min: f64,
    span: f64,
    inner: f64,
    bottom: f64,
    height: f64,
    inverted: bool,
) -> f64 {
    let logical = if raw {
        relative(price, base, mode)
    } else {
        price
    };
    let y = bottom + (inner - 1.0) * (logical - min) / span;
    if inverted {
        y
    } else {
        height - 1.0 - y
    }
}

#[no_mangle]
pub extern "C" fn axis_unproject(
    y: f64,
    min: f64,
    span: f64,
    inner: f64,
    bottom: f64,
    height: f64,
    inverted: bool,
) -> f64 {
    let y = if inverted { y } else { height - 1.0 - y };
    min + span * ((y - bottom) / (inner - 1.0))
}

#[no_mangle]
pub extern "C" fn axis_absolute(logical: f64, base: f64, mode: u8) -> f64 {
    if mode < 2 {
        return logical;
    }
    let relative = if mode == 3 { logical - 100.0 } else { logical };
    let signed = if base < 0.0 { -relative } else { relative };
    (signed / 100.0) * base + base
}

#[derive(Clone, Copy)]
enum PriceProjection {
    Sampled {
        from: f64,
        span: f64,
        from_y: f64,
        height: f64,
        log: Option<LogScale>,
    },
    Axis {
        mode: u8,
        base: f64,
        min: f64,
        units: f64,
        bottom: f64,
        height: f64,
        inverted: bool,
        log: LogScale,
    },
}

thread_local! { static PRICE: Cell<Option<PriceProjection>> = const { Cell::new(None) }; }

fn configure(from: f64, to: f64, from_y: f64, to_y: f64, log: Option<LogScale>) -> bool {
    let value = |p| log.map_or(p, |l| l.value(p));
    let from_value = value(from);
    let span = value(to) - from_value;
    let height = to_y - from_y;
    let valid = span.is_finite() && span > 0.0 && height.is_finite() && height != 0.0;
    PRICE.set(valid.then_some(PriceProjection::Sampled {
        from: from_value,
        span,
        from_y,
        height,
        log,
    }));
    valid
}

#[no_mangle]
pub extern "C" fn linear_prices(from: f64, to: f64, from_y: f64, to_y: f64) -> bool {
    configure(from, to, from_y, to_y, None)
}

#[no_mangle]
pub extern "C" fn log_prices(
    from: f64,
    to: f64,
    from_y: f64,
    to_y: f64,
    zero_y: f64,
    one_y: f64,
    hundred_y: f64,
) -> bool {
    if let Some(log) = LogScale::from_axis(zero_y, one_y, hundred_y) {
        return configure(from, to, from_y, to_y, Some(log));
    }
    host_prices();
    false
}

// Use the original OHLC renderer's operation order. Interpolating from two
// projected samples can move an extremum across a half-pixel rounding boundary.
#[no_mangle]
pub extern "C" fn candle_axis(
    mode: u8,
    base: f64,
    min: f64,
    max: f64,
    inner: f64,
    bottom: f64,
    height: f64,
    inverted: bool,
    digits: f64,
    offset: f64,
) -> bool {
    let valid = mode <= 3
        && min.is_finite()
        && max.is_finite()
        && max > min
        && inner.is_finite()
        && height > 0.0
        && (mode < 2 || base != 0.0);
    PRICE.set(valid.then_some(PriceProjection::Axis {
        mode,
        base,
        min,
        units: (inner - 1.0) / (max - min),
        bottom,
        height,
        inverted,
        log: LogScale { digits, offset },
    }));
    valid
}

#[no_mangle]
pub extern "C" fn host_prices() {
    PRICE.set(None);
}

#[no_mangle]
pub extern "C" fn price_y(price: f64) -> f64 {
    match PRICE.get() {
        Some(PriceProjection::Sampled {
            from,
            span,
            from_y,
            height,
            log,
        }) => {
            let value = log.map_or(price, |l| l.value(price));
            from_y + height * (value - from) / span
        }
        Some(PriceProjection::Axis {
            mode,
            base,
            min,
            units,
            bottom,
            height,
            inverted,
            log,
        }) => {
            let logical = match mode {
                1 => log.value(price),
                2 | 3 => relative(price, base, mode),
                _ => price,
            };
            let y = bottom + units * (logical - min);
            if inverted {
                y
            } else {
                height - 1.0 - y
            }
        }
        None => price,
    }
}

fn clipped_left(left: f64, right: f64, previous: Option<f64>) -> f64 {
    previous.map_or(left, |p| left.max(p + 1.0).min(right))
}

// One input row contains a logical index, four prices (or projected Y values)
// and the original open/close for selecting up/down colors on a fallback axis.
type Input = [f64; 7];
type Rectangle = [f64; 6]; // input index, color slot, x, y, width, height

#[derive(Default)]
struct Batch {
    input: Vec<Input>,
    layers: [Vec<Rectangle>; 3],
}
thread_local! {static BATCH: RefCell<Batch> = RefCell::default();}

#[no_mangle]
pub extern "C" fn candle_rows(count: usize) -> *mut f64 {
    BATCH.with_borrow_mut(|b| {
        b.input.resize(count, [0.; 7]);
        b.input.as_mut_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn candle_frame(
    width: f64,
    spacing: f64,
    factor: f64,
    right: f64,
    horizontal: f64,
    vertical: f64,
    wicks: bool,
    borders: bool,
) {
    let mut layout = candle_layout(spacing * factor, horizontal);
    BATCH.with_borrow_mut(|batch| {
        for layer in &mut batch.layers {
            layer.clear();
        }
        for (i, &[index, open, high, low, close, raw_open, raw_close]) in
            batch.input.iter().enumerate()
        {
            if index.is_nan() {
                continue;
            }
            let x = crate::viewport::bar_x(width, spacing, right, index);
            let down = usize::from(!(raw_close >= raw_open));
            let mut paint = |part: usize, x, y, w, h| {
                if w != 0.0 && h != 0.0 {
                    batch.layers[part].push([i as f64, (part * 2 + down) as f64, x, y, w, h]);
                }
            };
            raster(
                &mut layout,
                x,
                open,
                high,
                low,
                close,
                vertical,
                wicks,
                borders,
                &mut paint,
            );
        }
    });
}

#[no_mangle]
pub extern "C" fn candle_rects(layer: usize) -> *const f64 {
    BATCH.with_borrow(|b| b.layers[layer].as_ptr().cast())
}
#[no_mangle]
pub extern "C" fn candle_rect_count(layer: usize) -> usize {
    BATCH.with_borrow(|b| b.layers[layer].len())
}

fn raster(
    f: &mut Layout,
    x: f64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    vertical: f64,
    wicks: bool,
    borders: bool,
    paint: &mut impl FnMut(usize, f64, f64, f64, f64),
) {
    let (open, high, low, close) = (price_y(open), price_y(high), price_y(low), price_y(close));
    let pixel = |v: f64| (v * vertical + 0.5).floor();
    let x = (x * f.ratio + 0.5).floor();
    let top = pixel(open.min(close));
    let bottom = pixel(open.max(close));
    if wicks {
        let left = x - (f.wick / 2.0).floor();
        let right = left + f.wick - 1.0;
        let left = clipped_left(left, right, f.prev_wick);
        paint(0, left, pixel(high), right - left + 1.0, top - pixel(high));
        paint(
            0,
            left,
            bottom + 1.0,
            right - left + 1.0,
            pixel(low) - bottom,
        );
        f.prev_wick = Some(right);
    }
    let left = x - (f.width / 2.0).floor();
    let right = left + f.width - 1.0;
    let edge = f.wick;
    if borders {
        let x = clipped_left(left, right, f.prev_border);
        let width = right - x + 1.0;
        let height = bottom - top + 1.0;
        if f.spacing > 2.0 * edge {
            paint(1, x + edge, top, width - 2.0 * edge, edge);
            paint(1, x + edge, bottom - edge + 1.0, width - 2.0 * edge, edge);
            paint(1, x, top, edge, height);
            paint(1, right - edge + 1.0, top, edge, height);
        } else {
            paint(1, x, top, width, height);
        }
        f.prev_border = Some(right);
    }
    let inset = if borders { edge } else { 0.0 };
    if f.width > 2.0 * inset && bottom - top + 1.0 > 2.0 * inset {
        paint(
            2,
            left + inset,
            top + inset,
            f.width - 2.0 * inset,
            bottom - top + 1.0 - 2.0 * inset,
        );
    }
}

thread_local! {
    static AXIS_VALUES: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn axis_value_buffer(count: usize) -> *mut f64 {
    AXIS_VALUES.with_borrow_mut(|buf| {
        buf.resize(count, 0.0);
        buf.as_mut_ptr()
    })
}

/// The series renderer divides once for the visible run. Keep that operation
/// order distinct from the public single-price coordinate conversion.
#[no_mangle]
pub extern "C" fn axis_project_values(
    base: f64, mode: u8, min: f64, max: f64, inner: f64, bottom: f64, height: f64, inverted: bool,
) {
    let factor = (inner - 1.0) / (max - min);
    AXIS_VALUES.with_borrow_mut(|buf| {
        for value in buf {
            let logical = if matches!(mode, 2 | 3) { relative(*value, base, mode) } else { *value };
            let y = bottom + factor * (logical - min);
            *value = if inverted { y } else { height - 1.0 - y };
        }
    });
}

#[no_mangle]
pub extern "C" fn axis_margin(height: f64, share: f64, extra: f64) -> f64 {
    share * height + extra
}

#[no_mangle]
pub extern "C" fn axis_drawable_height(height: f64, top: f64, bottom: f64) -> f64 {
    height - top - bottom
}
