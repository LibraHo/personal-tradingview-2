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

// Horizontal, trend, Fibonacci and measurement drawings, respectively.
const COLORS: [&str; 4] = ["#c6d6e7", "#e3b76b", "#739dde", "#40bba8"];

#[no_mangle]
pub extern "C" fn drawing_color(kind: u32) -> *const u8 {
    COLORS.get(kind as usize).unwrap_or(&COLORS[2]).as_ptr()
}

// Low byte is the stroke width, high byte the Canvas dash mode.
#[no_mangle]
pub extern "C" fn drawing_pen(kind: u32, width: f64, style: f64) -> u32 {
    let solid = matches!(kind, 1 | 3);
    let width = match width {
        1. | 2. | 3. | 4. => width as u32,
        _ if solid => 2,
        _ => 1,
    };
    let style = match style {
        0. | 1. | 2. => style as u32,
        _ if solid => 0,
        _ => 2,
    };
    width | (style << 8)
}

#[no_mangle]
pub extern "C" fn drawing_anchors(
    kind: u32,
    axis: u32,
    t1: f64,
    p1: f64,
    t2: f64,
    p2: f64,
) -> bool {
    if !p1.is_finite() || p1 <= 0. {
        return false;
    }
    if kind == 0 {
        return true;
    }
    if !t1.is_finite() || !t2.is_finite() || !p2.is_finite() || p2 <= 0. {
        return false;
    }
    match (kind, axis) {
        (1 | 2, _) => t1 != t2,
        (3, 1) => t1 != t2 && p1 == p2,
        (3, 2) => t1 == t2 && p1 != p2,
        _ => false,
    }
}
