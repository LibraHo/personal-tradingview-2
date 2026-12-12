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

/// Visible logical endpoints clamp only the outside edge of the corresponding time range.
#[no_mangle]
pub extern "C" fn timeline_boundary(index: f64, upper: bool) -> i32 {
    TIMES.with_borrow(|times| {
        if index.is_nan() || times.is_empty() {
            return -1;
        }
        let low = index.floor();
        let rounded = if index - low >= 0.5 { low + 1.0 } else { low };
        let last = (times.len() - 1) as f64;
        let point = if upper { rounded.min(last) } else { rounded.max(0.0) };
        if point < 0.0 || point > last { -1 } else { point as i32 }
    })
}
