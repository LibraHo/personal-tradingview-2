//! Canvas strokes for trend rays, handles and measurements in CSS pixels.
use crate::drawing::ray_y;
use std::cell::RefCell;

#[repr(C)]
struct Command {
    operation: f64,
    a: f64,
    b: f64,
    c: f64,
}

// The drawing host resolves chart theme colors and executes these Canvas commands.
#[repr(u8)]
enum Operation {
    Clip,
    Pen,
    Move,
    Line,
    Stroke,
    HandlePen,
    Circle,
    Solid,
}

thread_local! { static COMMANDS: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) }; }

fn dash(style: u8) -> (f64, f64) {
    match style {
        1 => (1., 3.),
        2 => (6., 4.),
        _ => (0., 0.),
    }
}

#[no_mangle]
pub extern "C" fn measure_commands(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    width: f64,
    height: f64,
    horizontal: bool,
    selected: bool,
    line_width: f64,
    line_style: u8,
) -> usize {
    if !crate::drawing::measure_visible(x1, y1, x2, y2, width, height) {
        return 0;
    }
    COMMANDS.with_borrow_mut(|commands| {
        commands.clear();
        let mut emit = |operation: Operation, a, b, c| {
            commands.push(Command { operation: operation as u8 as f64, a, b, c });
        };
        let (on, off) = dash(line_style);
        emit(Operation::Pen, line_width + f64::from(u8::from(selected)), on, off);
        emit(Operation::Move, x1, y1, 0.);
        emit(Operation::Line, x2, y2, 0.);
        emit(Operation::Stroke, 0., 0., 0.);
        emit(Operation::Solid, 0., 0., 0.);
        let (dx, dy) = if horizontal { (0., 5.) } else { (5., 0.) };
        for (x, y) in [(x1, y1), (x2, y2)] {
            emit(Operation::Move, x - dx, y - dy, 0.);
            emit(Operation::Line, x + dx, y + dy, 0.);
        }
        emit(Operation::Stroke, 0., 0., 0.);
        commands.len()
    })
}

#[no_mangle]
pub extern "C" fn trend_commands(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    width: f64,
    height: f64,
    left: bool,
    right: bool,
    selected: bool,
    line_width: f64,
    line_style: u8,
) -> usize {
    COMMANDS.with_borrow_mut(|commands| {
        commands.clear();
        let mut emit = |operation: Operation, a, b, c| {
            commands.push(Command {
                operation: operation as u8 as f64,
                a,
                b,
                c,
            });
        };
        let (on, off) = dash(line_style);
        let thickness = if selected {
            (line_width + 2.).min(4.)
        } else {
            line_width
        };
        emit(Operation::Clip, width, height, 0.);
        emit(Operation::Pen, thickness, on, off);
        emit(Operation::Move, x1, y1, 0.);
        emit(Operation::Line, x2, y2, 0.);
        if left {
            emit(Operation::Move, 0., ray_y(0., x1, y1, x2, y2), 0.);
            emit(Operation::Line, x1, y1, 0.);
        }
        if right {
            emit(Operation::Move, x2, y2, 0.);
            emit(Operation::Line, width, ray_y(width, x1, y1, x2, y2), 0.);
        }
        emit(Operation::Stroke, 0., 0., 0.);
        if selected {
            emit(Operation::HandlePen, 2., 0., 0.);
            emit(Operation::Circle, x1, y1, 6.);
            emit(Operation::Circle, x2, y2, 6.);
        }
        commands.len()
    })
}

#[no_mangle]
pub extern "C" fn trend_command_buffer() -> *const f64 {
    COMMANDS.with_borrow(|commands| commands.as_ptr().cast())
}
