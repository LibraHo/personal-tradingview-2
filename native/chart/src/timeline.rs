//! Every chart has its own ascending timeline across all attached series, including whitespace.
use std::cell::RefCell;

thread_local! { static TIMES:RefCell<Vec<f64>>=const{RefCell::new(Vec::new())}; }

#[no_mangle]
pub extern "C" fn timeline_resize(total: usize) -> *mut f64 {
    TIMES.with_borrow_mut(|times| {
        times.resize(total, 0.0);
        times.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn timeline_find(time: f64, nearest: bool) -> i32 {
    TIMES.with_borrow(|times| {
        let Some(&last) = times.last() else { return -1 };
        if time > last {
            return if nearest { times.len() as i32 - 1 } else { -1 };
        }
        let index = times.partition_point(|v| *v < time);
        // The host chooses the successor within a gap, and clamps only past the final point.
        if !nearest && time < times[index] {
            -1
        } else {
            index as i32
        }
    })
}

#[no_mangle]
pub extern "C" fn timeline_at(index: usize) -> f64 {
    TIMES.with_borrow(|times| times.get(index).copied().unwrap_or(f64::NAN))
}
