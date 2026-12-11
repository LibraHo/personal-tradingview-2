//! Raster rules adapted from TradingView Lightweight Charts v5.2.1.
//! Copyright (c) 2026 TradingView, Inc. Apache-2.0; see LICENSE-lightweight-charts.
//! Rasterise an OHLC bar onto an existing bitmap price/time scale. Dimensions
//! follow the V1 layout, including the narrow-bar and odd/even wick alignment.
use std::cell::Cell;

#[link(wasm_import_module = "canvas")]
extern "C" {
    fn rect(kind: u32, x: f64, y: f64, width: f64, height: f64);
}

#[derive(Clone, Copy, Default)]
struct Layout {
    ratio: f64,
    spacing: f64,
    width: f64,
    wick: f64,
    prev_wick: Option<f64>,
    prev_border: Option<f64>,
}
thread_local! { static FRAME: Cell<Layout> = Cell::default(); }

#[no_mangle]
pub extern "C" fn begin_candles(spacing: f64, ratio: f64) {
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
    FRAME.set(Layout {
        ratio,
        spacing: scaled,
        width,
        wick,
        ..Layout::default()
    });
}

#[derive(Clone, Copy)]
struct PriceProjection {
    from: f64,
    span: f64,
    from_y: f64,
    height: f64,
}

thread_local! { static PRICE: Cell<Option<PriceProjection>> = const { Cell::new(None) }; }

#[no_mangle]
pub extern "C" fn linear_prices(from: f64, to: f64, from_y: f64, to_y: f64) {
    PRICE.set(Some(PriceProjection {
        from,
        span: to - from,
        from_y,
        height: to_y - from_y,
    }));
}
#[no_mangle]
pub extern "C" fn host_prices() {
    PRICE.set(None);
}

fn paint(color: u32, x: f64, y: f64, w: f64, h: f64) {
    if w != 0.0 && h != 0.0 {
        unsafe { rect(color, x, y, w, h) }
    }
}

fn clipped_left(left: f64, right: f64, previous: Option<f64>) -> f64 {
    previous.map_or(left, |p| left.max(p + 1.0).min(right))
}

// Coordinates arrive from the host's public scale API. The vertical pixel
// ratio can differ from the horizontal one on a resized high-DPI canvas.
#[no_mangle]
pub extern "C" fn projected_candle(
    x: f64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    vertical: f64,
    wicks: bool,
    borders: bool,
) {
    let mut f = FRAME.get();
    let project = |price| match PRICE.get() {
        Some(p) => p.from_y + p.height * (price - p.from) / p.span,
        None => price,
    };
    let (open, high, low, close) = (project(open), project(high), project(low), project(close));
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
    FRAME.set(f);
}
