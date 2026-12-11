//! Select actual wick endpoints inside both visible axes, keeping the first
//! occurrence when prices tie. Each chart has its own WASM instance.
use std::cell::RefCell;

struct Endpoints {
    lower: f64,
    upper: f64,
    width: f64,
    high: (i32, f64),
    low: (i32, f64),
}
impl Endpoints {
    const fn new(lower: f64, upper: f64, width: f64) -> Self {
        Self {
            lower,
            upper,
            width,
            high: (-1, f64::NEG_INFINITY),
            low: (-1, f64::INFINITY),
        }
    }

    fn include(&mut self, index: i32, x: f64, high: f64, low: f64) {
        if !(0.0..=self.width).contains(&x) {
            return;
        }
        let visible = self.lower..=self.upper;
        if high.is_finite() && visible.contains(&high) && high > self.high.1 {
            self.high = (index, high);
        }
        if low.is_finite() && visible.contains(&low) && low < self.low.1 {
            self.low = (index, low);
        }
    }
}

thread_local! {
    static TIPS: RefCell<Endpoints> = const { RefCell::new(Endpoints::new(0.0, 0.0, 0.0)) };
}

#[no_mangle]
pub extern "C" fn extremes_begin(a: f64, b: f64, width: f64) {
    let (lower, upper) = if a <= b { (a, b) } else { (b, a) };
    TIPS.with_borrow_mut(|s| *s = Endpoints::new(lower, upper, width));
}

#[no_mangle]
pub extern "C" fn extremes_bar(index: i32, x: f64, high: f64, low: f64) {
    TIPS.with_borrow_mut(|s| s.include(index, x, high, low));
}

#[no_mangle]
pub extern "C" fn extreme_index(high: bool) -> i32 {
    TIPS.with_borrow(|s| if high { s.high.0 } else { s.low.0 })
}

#[no_mangle]
pub extern "C" fn extreme_label_direction(x: f64, text_width: f64, width: f64) -> f64 {
    if x + text_width + 34.0 < width {
        1.0
    } else {
        -1.0
    }
}

#[no_mangle]
pub extern "C" fn extreme_label_y(y: f64, height: f64, high: bool) -> f64 {
    (y + if high { -15.0 } else { 15.0 })
        .min(height - 9.0)
        .max(9.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_both_axes_and_keeps_first_tied_vertex() {
        let mut tips = Endpoints::new(0.0, 10.0, 100.0);
        tips.include(0, -0.5, 10.0, 0.0);
        tips.include(1, 0.0, 9.0, -0.5);
        tips.include(2, 50.0, 9.0, f64::NAN);
        tips.include(3, 100.0, 11.0, 1.0);
        tips.include(4, f64::NAN, 10.0, 0.0);
        assert_eq!(tips.high, (1, 9.0));
        assert_eq!(tips.low, (3, 1.0));
    }
}
