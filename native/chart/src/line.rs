//! Straight and stepped line paths use the stroke boundaries and dash phase of
//! Lightweight Charts v5.2.1. Copyright (c) 2026 TradingView, Inc. Apache-2.0.
use std::cell::RefCell;

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Point {
    x: f64,
    y: f64,
    color: f64,
}

#[repr(C)]
struct Command {
    op: f64,
    a: f64,
    b: f64,
}

#[derive(Default)]
struct Path {
    points: Vec<Point>,
    commands: Vec<Command>,
}

impl Path {
    fn emit(&mut self, op: u8, a: f64, b: f64) {
        self.commands.push(Command {
            op: f64::from(op),
            a,
            b,
        });
    }

    fn build(&mut self, spacing: f64, rx: f64, ry: f64, stepped: bool, dash: f64) {
        self.commands.clear();
        let Some(&first) = self.points.first() else {
            return;
        };
        let mut color = first.color;
        if self.points.len() == 1 {
            self.emit(0, (first.x - spacing / 2.0) * rx, first.y * ry);
            self.emit(1, (first.x + spacing / 2.0) * rx, first.y * ry);
            self.emit(2, color, 0.0);
            return;
        }
        let (mut x, mut y) = (first.x * rx, first.y * ry);
        let mut distance = 0.0;
        let mut phase = 0.0;
        let mut finished = false;
        self.emit(0, x, y);
        for i in 1..self.points.len() {
            let p = self.points[i];
            let (nx, ny) = (p.x * rx, p.y * ry);
            let changed = p.color != color;
            if stepped {
                self.emit(1, nx, y);
                if dash > 0.0 {
                    distance += (p.x - self.points[i - 1].x).abs() * rx;
                }
                if changed {
                    self.emit(2, color, phase);
                    if dash > 0.0 {
                        distance %= dash;
                        phase = distance;
                    }
                    self.emit(0, nx, y);
                    color = p.color;
                }
                self.emit(1, nx, ny);
                if dash > 0.0 {
                    distance += (p.y - self.points[i - 1].y).abs() * ry;
                }
            } else {
                self.emit(1, nx, ny);
                if dash > 0.0 {
                    distance += (x - nx).hypot(y - ny);
                }
                if changed {
                    self.emit(2, color, phase);
                    if dash > 0.0 {
                        distance %= dash;
                        phase = distance;
                    }
                    self.emit(0, nx, ny);
                    color = p.color;
                }
            }
            finished = changed && !stepped;
            (x, y) = (nx, ny);
        }
        if !finished {
            self.emit(2, color, phase);
        }
    }
}

thread_local! { static PATH: RefCell<Path> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn line_points(len: usize) -> *mut f64 {
    PATH.with_borrow_mut(|path| {
        path.points.resize(len, Point::default());
        path.points.as_mut_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn line_path(
    spacing: f64,
    rx: f64,
    ry: f64,
    stepped: bool,
    dash: f64,
) -> *const f64 {
    PATH.with_borrow_mut(|path| {
        path.build(spacing, rx, ry, stepped, dash);
        path.commands.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn line_command_count() -> usize {
    PATH.with_borrow(|path| path.commands.len())
}
