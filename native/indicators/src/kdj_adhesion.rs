//! A KDJ band starts on the bar completing the run and is confirmed by the following candle.
use std::cell::RefCell;
#[derive(Default)]
struct Buffer {
    input: Vec<f64>,
    spans: Vec<[u32; 3]>,
}
thread_local! {static DATA:RefCell<Buffer>=RefCell::default();}

#[no_mangle]
pub extern "C" fn kdj_adhesion_input(count: usize) -> *mut f64 {
    DATA.with_borrow_mut(|b| {
        b.input.resize(count * 3, 0.0);
        b.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn kdj_adhesion_scan(spread: f64, length: f64) -> i32 {
    DATA.with_borrow_mut(|b| {
        b.spans.clear();
        let mut previous = 0;
        let mut run = 0_u32;
        for (i, row) in b
            .input
            .chunks_exact(3)
            .take((b.input.len() / 3).saturating_sub(1))
            .enumerate()
        {
            let (k, d, j) = (row[0], row[1], row[2]);
            let near = !row.iter().any(|v| v.is_nan())
                && k.max(d).max(j) - k.min(d).min(j) <= spread + 1e-12;
            let side = if near && k >= 75.0 && d >= 75.0 {
                1
            } else if near && k <= 25.0 && d <= 25.0 {
                2
            } else {
                0
            };
            run = if side == 0 {
                0
            } else if previous == side {
                run + 1
            } else {
                1
            };
            previous = side;
            if side == 0 || f64::from(run) < length {
                continue;
            }
            if f64::from(run) == length {
                b.spans.push([i as u32, i as u32, side]);
            } else if let Some(last) = b.spans.last_mut() {
                last[1] = i as u32;
            } else {
                return -1;
            }
        }
        b.spans.len() as i32
    })
}
#[no_mangle]
pub extern "C" fn kdj_adhesion_spans() -> *const u32 {
    DATA.with_borrow(|b| b.spans.as_ptr().cast())
}
