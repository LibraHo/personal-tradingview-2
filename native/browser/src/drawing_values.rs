//! Drawing measurements use the chart's actual time slots. Probe just the slots
//! needed for each endpoint so dragging a measure does not copy the whole history.
use crate::analytics_view::number;
use std::cell::RefCell;

struct Search {
    left: u32,
    right: u32,
    time: f64,
}
impl Search {
    fn mid(&self) -> u32 {
        self.left + (self.right - self.left) / 2
    }
    fn probe(&self) -> f64 {
        if self.left == self.right {
            -1.0 - f64::from(self.left)
        } else {
            f64::from(self.mid())
        }
    }
}
thread_local! {
    static SEARCH: RefCell<Vec<Search>> = const { RefCell::new(Vec::new()) };
    static LABEL: RefCell<String> = const { RefCell::new(String::new()) };
}

#[no_mangle]
pub extern "C" fn measure_slot_begin(size: u32, time: f64) -> f64 {
    let search = Search {
        left: 0,
        right: size.saturating_sub(1),
        time,
    };
    let probe = search.probe();
    SEARCH.with_borrow_mut(|s| s.push(search));
    probe
}
#[no_mangle]
pub extern "C" fn measure_slot_sample(value: f64) -> f64 {
    SEARCH.with_borrow_mut(|s| {
        let search = s.last_mut().expect("active measurement");
        let mid = search.mid();
        if value < search.time {
            search.left = mid + 1;
        } else {
            search.right = mid;
        }
        search.probe()
    })
}
#[no_mangle]
pub extern "C" fn measure_slot_end() {
    SEARCH.with_borrow_mut(|s| s.pop());
}
#[no_mangle]
pub extern "C" fn measure_nearest(right: u32, time: f64, left_time: f64, right_time: f64) -> u32 {
    if right > 0 && time - left_time < right_time - time {
        right - 1
    } else {
        right
    }
}

#[no_mangle]
pub extern "C" fn measure_price_label(start: f64, end: f64) -> *const u8 {
    let delta = end - start;
    let sign = if delta > 0. { "+" } else { "" };
    let digits = if !start.is_nan() && !end.is_nan() && (start < 1. || end < 1.) {
        4
    } else {
        2
    };
    let text = format!(
        "价差 {sign}{}（{sign}{}%）",
        number(delta, digits),
        number(100. * delta / start, 2)
    );
    LABEL.with_borrow_mut(|label| {
        *label = text;
        label.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn measure_slot_label(a: f64, b: f64) -> *const u8 {
    LABEL.with_borrow_mut(|label| {
        *label = if a < 0.0 || b < 0.0 {
            "区间未覆盖".into()
        } else {
            format!("相隔 {} 根 K 线", (a as u32).abs_diff(b as u32))
        };
        label.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn measure_label_len() -> usize {
    LABEL.with_borrow(|label| label.len())
}
#[no_mangle]
pub extern "C" fn drawing_ratio(ratio: f64) -> bool {
    (0.0..=4.236).contains(&ratio)
}
#[no_mangle]
pub extern "C" fn drawing_fib_price(start: f64, end: f64, ratio: f64) -> f64 {
    end + (start - end) * ratio
}
