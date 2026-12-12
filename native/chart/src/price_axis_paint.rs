//! Pixel geometry for the price-axis border, tick path and measured price labels.
//! Adapted from Lightweight Charts 5.2.1, Copyright TradingView, Apache-2.0.
use std::cell::RefCell;

thread_local! {static FRAME: RefCell<Vec<f64>> = const {RefCell::new(Vec::new())};}

// Header contains x, width and height. Each mark contributes its coordinate
// and the glyph midpoint correction supplied by the browser.
#[no_mangle]
pub extern "C" fn price_axis_frame(count: usize) -> *mut f64 {
    FRAME.with_borrow_mut(|f| {
        f.resize(3 + 2 * count, 0.0);
        f.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn price_axis_border(left: bool, bitmap_width: f64, border: f64, ratio: f64) {
    FRAME.with_borrow_mut(|f| {
        f[1] = (border * ratio).floor().max(1.0);
        f[0] = if left { bitmap_width - f[1] } else { 0.0 };
    });
}

fn tick_x(left: bool, width: f64, length: f64) -> f64 {
    if left {
        width - length
    } else {
        0.0
    }
}

#[no_mangle]
pub extern "C" fn price_axis_strokes(left: bool, width: f64, length: f64, rx: f64, ry: f64) {
    FRAME.with_borrow_mut(|f| {
        f[0] = (tick_x(left, width, length) * rx).floor();
        f[1] = (length * rx + 0.5).floor();
        f[2] = ry.floor().max(1.0);
        let offset = (ry * 0.5).floor();
        for mark in f[3..].chunks_exact_mut(2) {
            mark[0] = (mark[0] * ry + 0.5).floor() - offset;
        }
    });
}

#[no_mangle]
pub extern "C" fn price_axis_text(left: bool, width: f64, length: f64, padding: f64) {
    FRAME.with_borrow_mut(|f| {
        let x = tick_x(left, width, length);
        let offset = if left {
            x - padding
        } else {
            x + length + padding
        };
        f[0] = (offset + 0.5).floor();
        for mark in f[3..].chunks_exact_mut(2) {
            mark[0] += mark[1];
        }
    });
}

thread_local! {static BADGE: RefCell<[f64;16]> = const {RefCell::new([0.;16])};}

// Emit the filled body and its corner radii, a signed tick, an optional
// separator and the media-space text anchor. The browser only executes them.
#[no_mangle]
pub extern "C" fn price_badge(
    right: bool,
    media_width: f64,
    bitmap_width: f64,
    rx: f64,
    ry: f64,
    y: f64,
    border: f64,
    show_separator: bool,
    show_tick: bool,
    move_text: bool,
    show_border: bool,
    tick_length: f64,
    inner: f64,
    outer: f64,
    font: f64,
    top: f64,
    bottom: f64,
    measured: f64,
    correction: f64,
) -> *const f64 {
    let separator = if show_separator { border } else { 0. };
    let tick = if show_tick || !move_text {
        tick_length
    } else {
        0.
    };
    let height = font + top + bottom;
    let width = border + inner + outer + measured.ceil() + tick;
    let tick_height = ry.floor().max(1.);
    let mut h = (height * ry + 0.5).floor();
    if h % 2. != tick_height % 2. {
        h += 1.;
    }
    let edge = if separator > 0. {
        (separator * rx).floor().max(1.)
    } else {
        0.
    };
    let w = (width * rx + 0.5).floor();
    let tick_width = (tick * rx + 0.5).floor();
    let mid = (y * ry + 0.5).floor() - (ry * 0.5).floor();
    let y1 = (mid + tick_height / 2. - h / 2.).floor();
    let y2 = y1 + h;
    let (inside, outside, tick_x, text_x) = if right {
        let x = bitmap_width - edge;
        (
            x,
            x - w,
            x - tick_width,
            media_width - separator - tick - inner - separator,
        )
    } else {
        (edge, edge + w, edge + tick_width, separator + tick + inner)
    };
    BADGE.with_borrow_mut(|f| {
        *f = [
            if right { outside } else { inside },
            y1,
            w,
            h,
            if right { 2. * rx } else { 0. },
            if right { 0. } else { 2. * rx },
            inside,
            mid,
            if show_tick { tick_x - inside } else { 0. },
            tick_height,
            if right { bitmap_width - edge } else { 0. },
            y1,
            if show_border { edge } else { 0. },
            y2 - y1,
            text_x,
            (y1 / ry + y2 / ry) / 2. + correction,
        ];
        f.as_ptr()
    })
}
