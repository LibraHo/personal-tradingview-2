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
