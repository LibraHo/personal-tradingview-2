//! Line and marker paths and hit geometry follow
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
    fn controls(&self, i: usize) -> (Point, Point) {
        let start = self.points[i - 1];
        let end = self.points[i];
        let before = self.points[i.saturating_sub(2)];
        let after = self.points[(i + 1).min(self.points.len() - 1)];
        (
            Point {
                x: start.x + (end.x - before.x) / 6.0,
                y: start.y + (end.y - before.y) / 6.0,
                ..start
            },
            Point {
                x: end.x - (after.x - start.x) / 6.0,
                y: end.y - (after.y - start.y) / 6.0,
                ..end
            },
        )
    }

    fn emit(&mut self, op: u8, a: f64, b: f64) {
        self.commands.push(Command {
            op: f64::from(op),
            a,
            b,
        });
    }

    fn stroke(
        &mut self,
        spacing: f64,
        rx: f64,
        ry: f64,
        line_type: i32,
        dash: f64,
        from: usize,
        to: usize,
    ) {
        let stepped = line_type == 1;
        let first = self.points[from];
        let mut color = first.color;
        if to - from == 1 {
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
        for i in from + 1..to {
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
                let chord = (x - nx).hypot(y - ny);
                if line_type == 2 {
                    let (a, b) = self.controls(i);
                    let (ax, ay, bx, by) = (a.x * rx, a.y * ry, b.x * rx, b.y * ry);
                    self.emit(3, ax, ay);
                    self.emit(4, bx, by);
                    self.emit(5, nx, ny);
                    if dash > 0.0 {
                        let polygon = (x - ax).hypot(y - ay)
                            + (ax - bx).hypot(ay - by)
                            + (bx - nx).hypot(by - ny);
                        distance += (chord + polygon) / 2.0;
                    }
                } else {
                    self.emit(1, nx, ny);
                    if dash > 0.0 {
                        distance += chord;
                    }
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
    fn markers(&mut self, rx: f64, ry: f64, radius: f64, from: usize, to: usize) {
        let correction = (rx.floor().max(1.0) % 2.0) / 2.0;
        let mut color = None;
        for i in (from..to).rev() {
            let p = self.points[i];
            if color != Some(p.color) {
                if color.is_some() {
                    self.emit(8, 0.0, 0.0);
                }
                self.emit(6, p.color, radius * ry + correction);
                color = Some(p.color);
            }
            self.emit(7, (p.x * rx + 0.5).floor() + correction, p.y * ry);
        }
        self.emit(8, 0.0, 0.0);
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
    line_type: i32,
    dash: f64,
    from: usize,
    to: usize,
    radius: f64,
) -> *const f64 {
    PATH.with_borrow_mut(|path| {
        path.commands.clear();
        if from < to && to <= path.points.len() {
            if line_type >= 0 {
                path.stroke(spacing, rx, ry, line_type, dash, from, to);
            }
            if radius > 0.0 {
                path.markers(rx, ry, radius, from, to);
            }
        }
        path.commands.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn line_command_count() -> usize {
    PATH.with_borrow(|path| path.commands.len())
}

fn segment_distance(x: f64, y: f64, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    if dx == 0.0 && dy == 0.0 {
        return (x - a.x).hypot(y - a.y);
    }
    let t = (((x - a.x) * dx + (y - a.y) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - (a.x + t * dx)).hypot(y - (a.y + t * dy))
}

#[no_mangle]
pub extern "C" fn line_point_distance(
    x: f64,
    y: f64,
    from: usize,
    to: usize,
    radius: f64,
    single_width: f64,
    single_radius: f64,
) -> f64 {
    PATH.with_borrow(|p| {
        let mut best = f64::INFINITY;
        for &point in &p.points[from..to] {
            let d = (x - point.x).hypot(y - point.y);
            if d <= radius {
                best = best.min(d);
            }
        }
        if single_width >= 0.0 && to - from == 1 {
            let at = p.points[from];
            let d = segment_distance(
                x,
                y,
                Point {
                    x: at.x - single_width,
                    ..at
                },
                Point {
                    x: at.x + single_width,
                    ..at
                },
            );
            if d <= single_radius {
                best = best.min(d);
            }
        }
        best
    })
}

#[no_mangle]
pub extern "C" fn line_stroke_distance(
    x: f64,
    y: f64,
    from: usize,
    to: usize,
    line_type: i32,
    radius: f64,
) -> f64 {
    PATH.with_borrow(|p| {
        let mut best = f64::INFINITY;
        for i in from + 1..to {
            let a = p.points[i - 1];
            let b = p.points[i];
            let d = match line_type {
                1 => {
                    let corner = Point {
                        x: b.x,
                        y: a.y,
                        ..a
                    };
                    segment_distance(x, y, a, corner).min(segment_distance(x, y, corner, b))
                }
                2 => {
                    let (c1, c2) = p.controls(i);
                    if ![a.x, b.x, c1.x, c2.x, a.y, b.y, c1.y, c2.y]
                        .iter()
                        .all(|n| n.is_finite())
                    {
                        continue;
                    }
                    let mut previous = a;
                    let mut distance = f64::INFINITY;
                    for k in 1..=12 {
                        let t = f64::from(k) / 12.0;
                        let u = 1.0 - t;
                        let bezier = |v1: f64, v2: f64, v3: f64, v4: f64| {
                            u * u * u * v1
                                + 3.0 * u * u * t * v2
                                + 3.0 * u * t * t * v3
                                + t * t * t * v4
                        };
                        let current = Point {
                            x: bezier(a.x, c1.x, c2.x, b.x),
                            y: bezier(a.y, c1.y, c2.y, b.y),
                            ..a
                        };
                        distance = distance.min(segment_distance(x, y, previous, current));
                        previous = current;
                    }
                    distance
                }
                _ => segment_distance(x, y, a, b),
            };
            if d <= radius {
                best = best.min(d);
            }
        }
        best
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marker_over_stroke_and_isolated_point_bounds() {
        PATH.with_borrow_mut(|path| {
            path.points = vec![
                Point {
                    x: 10.0,
                    y: 20.0,
                    color: 0.0,
                },
                Point {
                    x: 30.0,
                    y: 20.0,
                    color: 1.0,
                },
            ];
        });
        assert_eq!(line_point_distance(13.0, 24.0, 0, 2, 5.0, -1.0, 5.0), 5.0);
        assert_eq!(line_stroke_distance(13.0, 24.0, 0, 2, 0, 5.0), 4.0);
        assert!(line_point_distance(18.0, 20.0, 0, 2, 5.0, -1.0, 5.0).is_infinite());
        assert_eq!(line_point_distance(19.0, 20.0, 0, 1, -1.0, 6.0, 3.0), 3.0);
        assert!(line_point_distance(19.1, 20.0, 0, 1, -1.0, 6.0, 3.0).is_infinite());
    }
}

/// Hit geometry is kept with the painted series. Only pass the candidates and
/// their control neighbours to the shared path scratch space.
pub(crate) fn hit_visible(
    samples: &[[f64; 4]],
    controls: [[f64; 2]; 2],
    x: f64,
    y: f64,
    spacing: f64,
    width: f64,
    marker: f64,
    tolerance: f64,
    line_type: i32,
) -> Option<(f64, bool)> {
    if samples.is_empty() {
        return None;
    }
    let radius = (width * 0.5).max(marker) + tolerance;
    let first = samples
        .partition_point(|p| p[1] < x - radius)
        .saturating_sub(1);
    let last = (samples.partition_point(|p| p[1] <= x + radius) + 1).min(samples.len());
    if first >= last {
        return None;
    }
    let pad = usize::from(line_type == 2);
    PATH.with_borrow_mut(|path| {
        path.points.clear();
        let point = |[x, y]: [f64; 2]| Point { x, y, color: 0. };
        let at = |i: usize| {
            let p = samples[i];
            point([p[1], p[2]])
        };
        if pad != 0 {
            path.points.push(if first == 0 {
                point(controls[0])
            } else {
                at(first - 1)
            });
        }
        path.points.extend((first..last).map(at));
        if pad != 0 {
            path.points.push(if last == samples.len() {
                point(controls[1])
            } else {
                at(last)
            });
        }
    });
    let (from, to) = (pad, pad + last - first);
    let single = samples.len() == 1;
    if marker > 0. || single {
        let half = if single {
            (spacing * 0.5).max(radius)
        } else {
            -1.
        };
        let dots = if marker > 0. { marker + tolerance } else { -1. };
        let d = line_point_distance(x, y, from, to, dots, half, radius);
        if d.is_finite() {
            return Some((d, true));
        }
    }
    let d = line_stroke_distance(x, y, from, to, line_type, radius);
    d.is_finite().then_some((d, false))
}
