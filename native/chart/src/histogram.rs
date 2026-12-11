//! Bitmap alignment adapted from TradingView Lightweight Charts v5.2.1.
//! Copyright (c) 2026 TradingView, Inc. Apache-2.0; see LICENSE-lightweight-charts.
use std::cell::RefCell;

#[link(wasm_import_module = "canvas")]
extern "C" {
    fn rect(index: u32, x: f64, y: f64, w: f64, h: f64);
}

#[derive(Default)]
struct Column {
    index: u32,
    time: f64,
    left: f64,
    right: f64,
    rounded_up: bool,
    y: f64,
}

#[derive(Default)]
struct Histogram {
    gap: f64,
    column_width: f64,
    spacing: f64,
    ratio_x: f64,
    ratio_y: f64,
    base: f64,
    columns: Vec<Column>,
}

impl Histogram {
    fn add(&mut self, index: u32, time: f64, x: f64, y: f64) {
        let center = x * self.ratio_x;
        let rounded = (center + 0.5).floor();
        let mut left = rounded - (self.column_width / 2.0).floor();
        let right = left + self.column_width - 1.0;
        if let Some(previous) = self.columns.last_mut() {
            if time == previous.time + 1.0 && left - previous.right != self.gap + 1.0 {
                if previous.rounded_up {
                    previous.right = left - self.gap - 1.0;
                } else {
                    left = previous.right + self.gap + 1.0;
                }
            }
        }
        self.columns.push(Column {
            index,
            time,
            left,
            right,
            rounded_up: rounded > center,
            y,
        });
    }

    fn draw(&mut self) {
        let mut min_width = self.spacing.ceil();
        for c in &mut self.columns {
            c.right = c.right.max(c.left);
            min_width = min_width.min(c.right - c.left + 1.0);
        }
        let tick = self.ratio_y.floor().max(1.0);
        let half = (tick / 2.0).floor();
        let base = (self.base * self.ratio_y + 0.5).floor() - half;
        for c in &self.columns {
            let (mut left, mut right) = (c.left, c.right);
            if self.gap > 0.0 && min_width < 4.0 && right - left + 1.0 > min_width {
                if c.rounded_up {
                    right -= 1.0
                } else {
                    left += 1.0
                }
            }
            let y = (c.y * self.ratio_y + 0.5).floor();
            let (top, bottom) = if y <= base {
                (y, base + tick)
            } else {
                (base, y - half + tick)
            };
            unsafe { rect(c.index, left, top, right - left + 1.0, bottom - top) };
        }
    }
}

thread_local! { static STATE: RefCell<Histogram> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn histogram_begin(bar_spacing: f64, ratio_x: f64, ratio_y: f64, base: f64) {
    STATE.with_borrow_mut(|s| {
        s.spacing = bar_spacing * ratio_x;
        s.gap = if s.spacing.ceil() <= 1.0 {
            0.0
        } else {
            ratio_x.floor().max(1.0)
        };
        s.column_width = (s.spacing + 0.5).floor() - s.gap;
        s.ratio_x = ratio_x;
        s.ratio_y = ratio_y;
        s.base = base;
        s.columns.clear();
    });
}

#[no_mangle]
pub extern "C" fn histogram_bar(index: u32, time: f64, x: f64, y: f64) {
    STATE.with_borrow_mut(|s| s.add(index, time, x, y));
}

#[no_mangle]
pub extern "C" fn histogram_draw() {
    STATE.with_borrow_mut(Histogram::draw);
}
