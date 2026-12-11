//! Present a minute footprint and CVD on the same coordinates used by the chart.
use std::{cell::RefCell, cmp::Ordering};

#[derive(Default)]
struct View {
    numbers: Vec<f64>,
    order: Vec<u32>,
}

thread_local! { static VIEW: RefCell<View> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn flow_view_numbers(length: usize) -> *mut f64 {
    VIEW.with_borrow_mut(|v| {
        v.numbers.resize(length, 0.0);
        v.numbers.as_mut_ptr()
    })
}

// Replace minute-of-day/CVD pairs with X/Y pairs in place.
#[no_mangle]
pub extern "C" fn flow_line() -> f64 {
    VIEW.with_borrow_mut(|v| project_line(&mut v.numbers))
}

pub(super) fn project_line(pairs: &mut [f64]) -> f64 {
    let first = pairs[0];
    let last = pairs[pairs.len() - 2];
    let width = (last - first).max(1.0);
    let (mut low, mut high) = (0.0_f64, 0.0_f64);
    for &value in pairs.iter().skip(1).step_by(2) {
        if value.is_nan() {
            low = f64::NAN;
            high = f64::NAN;
            break;
        }
        low = low.min(value);
        high = high.max(value);
    }
    let range = high - low;
    let height = if range.is_nan() {
        range
    } else {
        range.max(1.0)
    };
    for pair in pairs.chunks_exact_mut(2) {
        pair[0] = 10.0 + 580.0 * (pair[0] - first) / width;
        pair[1] = 110.0 - 100.0 * (pair[1] - low) / height;
    }
    110.0 + 100.0 * low / height
}

// Sort prices descending; the first of tied total volumes is the point of control.
#[no_mangle]
pub extern "C" fn flow_footprint() -> *const u32 {
    VIEW.with_borrow_mut(|v| {
        let levels = &v.numbers;
        rank_levels(levels, &mut v.order);
        v.order.as_ptr()
    })
}

pub(super) fn rank_levels(levels: &[f64], order: &mut Vec<u32>) {
    order.clear();
    order.extend(0..(levels.len() / 4) as u32);
    order.sort_by(|&a, &b| {
        levels[4 * b as usize]
            .partial_cmp(&levels[4 * a as usize])
            .unwrap_or(Ordering::Equal)
    });
    let volume = |i: u32| {
        let p = i as usize * 4;
        levels[p + 1] + levels[p + 2] + levels[p + 3]
    };
    let mut poc = order[0];
    for &i in &order[1..] {
        if volume(i) > volume(poc) {
            poc = i;
        }
    }
    order.push(poc);
}
