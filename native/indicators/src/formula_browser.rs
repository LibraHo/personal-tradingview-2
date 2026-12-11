use crate::formula::Program;
use std::cell::RefCell;

#[derive(Default)]
struct State {
    text: Vec<u8>,
    error: String,
    program: Option<Program>,
    bars: Vec<[f64; 5]>,
    output: Vec<[f64; 2]>,
}
thread_local! {static STATE: RefCell<State> = RefCell::new(State::default());}

#[no_mangle]
pub extern "C" fn formula_text(size: usize) -> *mut u8 {
    STATE.with_borrow_mut(|s| {
        s.text.resize(size, 0);
        s.text.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn formula_compile() -> i32 {
    STATE.with_borrow_mut(|s| {
        s.error.clear();
        match Program::compile(std::str::from_utf8(&s.text).unwrap_or("")) {
            Ok(program) => {
                let fields = i32::from(program.fields);
                s.program = Some(program);
                fields
            }
            Err(message) => {
                s.program = None;
                s.error = message;
                -1
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn formula_bars(size: usize) -> *mut f64 {
    STATE.with_borrow_mut(|s| {
        s.bars.resize(size, [0.; 5]);
        s.bars.as_mut_ptr().cast()
    })
}
#[no_mangle]
pub extern "C" fn formula_run() -> *const f64 {
    STATE.with_borrow_mut(|s| {
        s.error.clear();
        match s
            .program
            .as_ref()
            .expect("compiled formula")
            .evaluate(&s.bars)
        {
            Ok(values) => {
                s.output.clear();
                s.output
                    .extend(values.into_iter().map(|v| v.map_or([0., 0.], |x| [x, 1.])));
                s.output.as_ptr().cast()
            }
            Err(message) => {
                s.error = message;
                std::ptr::null()
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn formula_error_len() -> usize {
    STATE.with_borrow(|s| s.error.len())
}
#[no_mangle]
pub extern "C" fn formula_error_ptr() -> *const u8 {
    STATE.with_borrow(|s| s.error.as_ptr())
}
