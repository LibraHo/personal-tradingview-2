//! Pixel alignment and dash patterns for pane grids and crosshair strokes.
//! Adapted from Lightweight Charts v5.2.1, Copyright TradingView, Apache-2.0.
use std::cell::RefCell;

#[derive(Default)]
struct Lines {
    positions: Vec<f64>,
    // width, dash lengths, along-axis start/end, then perpendicular positions
    stroke: Vec<f64>,
    price_stroke: [f64; 3],
    cursor_marks: Vec<f64>,
}

fn line_dash(style: u8, width: f64) -> (f64, f64) {
    match style {
        1 => (width, width),
        2 => (2.0 * width, 2.0 * width),
        3 => (6.0 * width, 6.0 * width),
        4 => (width, 4.0 * width),
        _ => (0.0, 0.0),
    }
}

impl Lines {
    fn layout(&mut self, grid: bool, scale: f64, width: f64, length: f64, style: u8) {
        let (dash, gap) = line_dash(style, width);
        let correction = if width % 2.0 != 0.0 { 0.5 } else { 0.0 };
        let (start, end) = if grid {
            (correction - width, correction + length + width)
        } else {
            (0.0, length)
        };
        self.stroke.clear();
        self.stroke.extend([width, dash, gap, start, end]);
        for &position in &self.positions {
            let at = (position * scale + 0.5).floor();
            if grid || at >= 0.0 {
                self.stroke.push(at + correction);
            }
        }
    }
}

thread_local! {static LINES:RefCell<Lines>=RefCell::default();}

#[no_mangle]
pub extern "C" fn pane_line_positions(count: usize) -> *mut f64 {
    LINES.with_borrow_mut(|lines| {
        lines.positions.resize(count, 0.0);
        lines.positions.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn pane_line_stroke(
    grid: bool,
    scale: f64,
    line_width: f64,
    fallback: f64,
    length: f64,
    style: u8,
) -> *const f64 {
    LINES.with_borrow_mut(|lines| {
        let pixels = line_width.floor();
        // Canvas ignores a zero lineWidth and retains the preceding width.
        let width = if grid {
            pixels.max(1.0)
        } else if pixels > 0.0 {
            pixels
        } else {
            fallback
        };
        lines.layout(grid, scale, width, length, style);
        lines.stroke.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn pane_line_count() -> usize {
    LINES.with_borrow(|lines| lines.stroke.len().saturating_sub(5))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bitmap_offsets_dash_and_negative_coordinates() {
        let mut lines = Lines {
            positions: vec![-0.5, 1.25],
            ..Default::default()
        };
        lines.layout(true, 2.0, 1.0, 40.0, 4);
        assert_eq!(lines.stroke, [1.0, 1.0, 4.0, -0.5, 41.5, -0.5, 3.5]);
        lines.layout(false, 2.0, 2.0, 40.0, 3);
        assert_eq!(lines.stroke, [2.0, 12.0, 12.0, 0.0, 40.0, 3.0]);
    }
}

/// Horizontal support, last-price and baseline lines share the v5.2.1 seven-pixel grab area.
#[no_mangle]
pub extern "C" fn price_line_hit(y: f64, center: f64, width: f64) -> f64 {
    if y >= center - width - 7. && y <= center + width + 7. {
        (y - center).abs()
    } else {
        -1.
    }
}

/// Round as JavaScript does, including a coordinate immediately below a half pixel.
#[no_mangle]
pub extern "C" fn price_line_pixel(y: f64, scale: f64, height: f64) -> f64 {
    let raw = y * scale;
    let floor = raw.floor();
    let pixel = if raw - floor >= 0.5 {
        floor + 1.
    } else {
        floor
    };
    if pixel < 0. || pixel > height {
        f64::NEG_INFINITY
    } else {
        pixel
    }
}

#[no_mangle]
pub extern "C" fn price_line_stroke(y: f64, width: f64, style: f64) -> *const f64 {
    LINES.with_borrow_mut(|lines| {
        let known = if style.fract() == 0. && (0.0..=4.0).contains(&style) {
            style as u8
        } else {
            0
        };
        let (dash, gap) = line_dash(known, width);
        lines.price_stroke = [y + if width % 2. != 0. { 0.5 } else { 0. }, dash, gap];
        lines.price_stroke.as_ptr()
    })
}

/// The vertical guide and indicator dots follow the same time on all panes.
/// The horizontal guide belongs to the pane holding the pointer.
#[no_mangle]
pub extern "C" fn cursor_layers(
    visible: bool,
    hidden: bool,
    selected: bool,
    vertical: bool,
    horizontal: bool,
) -> u32 {
    if !visible || hidden {
        return 0;
    }
    u32::from(vertical) | (u32::from(selected && horizontal) << 1) | 4
}

/// Marker inputs are ordinate, radius and border thickness in CSS pixels.
/// Output records overwrite each input with device Y, inner and outer radii.
#[no_mangle]
pub extern "C" fn cursor_mark_input(count: usize) -> *mut f64 {
    LINES.with_borrow_mut(|lines| {
        lines.cursor_marks.resize(count * 3, 0.);
        lines.cursor_marks.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn cursor_mark_layout(x: f64, ratio_x: f64, ratio_y: f64) -> f64 {
    let correction = ratio_x.floor().max(1.) % 2. / 2.;
    LINES.with_borrow_mut(|lines| {
        for point in lines.cursor_marks.chunks_exact_mut(3) {
            let radius = point[1];
            let border = point[2];
            point[0] *= ratio_y;
            point[1] = radius * ratio_y + correction;
            point[2] = if border > 0. {
                (radius + border) * ratio_y + correction
            } else {
                0.
            };
        }
    });
    (x * ratio_x + 0.5).floor() + correction
}
