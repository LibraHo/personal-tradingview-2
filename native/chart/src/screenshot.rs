//! Compose the actual pane, separator and axis bitmaps in device pixels, in paint order.
use std::cell::RefCell;

#[derive(Clone, Copy)]
#[repr(u8)]
enum Surface {
    Left,
    Pane,
    Right,
    Separator,
    Time,
    LeftStub,
    RightStub,
}
#[derive(Clone, Copy)]
enum Step {
    Tile(Surface, usize),
    ColumnWidth(Surface),
    TimeSize,
    DrawLeft,
    StubWidth,
    DrawTime,
    DrawRight,
}
#[derive(Default)]
struct Capture {
    steps: Vec<Step>,
    position: usize,
    paint: bool,
    width: f64,
    height: f64,
    column_y: f64,
    time_x: f64,
    time_width: f64,
    time_height: f64,
    command: [f64; 5],
}
thread_local! {static CAPTURES:RefCell<Vec<Capture>>=const{RefCell::new(Vec::new())};}

impl Capture {
    fn column(&mut self, surface: Surface, panes: usize) {
        for i in 0..panes {
            self.steps.push(Step::Tile(surface, i));
            if i + 1 < panes {
                self.steps.push(Step::Tile(Surface::Separator, i));
            }
        }
        self.steps.push(Step::ColumnWidth(surface));
    }
    fn measured(&mut self, width: f64, height: f64) {
        if self.position == 0 {
            return;
        }
        match self.steps[self.position - 1] {
            Step::Tile(..) => self.column_y += height,
            Step::ColumnWidth(surface) => {
                self.width += width;
                if matches!(surface, Surface::Pane) {
                    self.height = self.column_y
                }
                self.column_y = 0.;
            }
            Step::TimeSize => {
                self.time_width = width;
                self.time_height = height;
            }
            Step::StubWidth => self.time_x = width,
            Step::DrawTime => self.time_x += self.time_width,
            Step::DrawLeft | Step::DrawRight => (),
        }
    }
    fn next(&mut self, width: f64, height: f64) -> *const f64 {
        self.measured(width, height);
        let Some(step) = self.steps.get(self.position) else {
            self.command = [-1., 0., self.width, self.height + self.time_height, 0.];
            return self.command.as_ptr();
        };
        self.position += 1;
        // Flags select bitmap measurement (1), drawing (2), and the top-layer argument (4).
        let (surface, index, x, y, flags) = match *step {
            Step::Tile(s, i) => (
                s,
                i,
                self.width,
                self.column_y,
                1 | if self.paint {
                    if matches!(s, Surface::Separator) {
                        2
                    } else {
                        6
                    }
                } else {
                    0
                },
            ),
            Step::ColumnWidth(s) => (s, 0, 0., 0., 1),
            Step::TimeSize => (Surface::Time, 0, 0., 0., 1),
            Step::DrawLeft => (Surface::LeftStub, 0, 0., self.height, 2),
            Step::StubWidth => (Surface::Left, 0, 0., 0., 1),
            Step::DrawTime => (Surface::Time, 0, self.time_x, self.height, 6),
            Step::DrawRight => (Surface::RightStub, 0, self.time_x, self.height, 2),
        };
        self.command = [surface as u8 as f64, index as f64, x, y, flags as f64];
        self.command.as_ptr()
    }
}
#[no_mangle]
pub extern "C" fn chart_capture_begin(
    panes: usize,
    left: bool,
    right: bool,
    time: bool,
    paint: bool,
) {
    let mut capture = Capture {
        paint,
        ..Capture::default()
    };
    if left {
        capture.column(Surface::Left, panes)
    }
    capture.column(Surface::Pane, panes);
    if right {
        capture.column(Surface::Right, panes)
    }
    if time {
        capture.steps.push(Step::TimeSize);
        if paint {
            if left {
                capture.steps.extend([Step::DrawLeft, Step::StubWidth]);
            }
            capture.steps.push(Step::DrawTime);
            if right {
                capture.steps.push(Step::DrawRight);
            }
        }
    }
    CAPTURES.with_borrow_mut(|captures| captures.push(capture));
}
#[no_mangle]
pub extern "C" fn chart_capture_next(width: f64, height: f64) -> *const f64 {
    CAPTURES.with_borrow_mut(|captures| captures.last_mut().unwrap().next(width, height))
}
#[no_mangle]
pub extern "C" fn chart_capture_end() {
    CAPTURES.with_borrow_mut(|captures| captures.pop());
}
