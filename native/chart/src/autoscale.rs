//! Combine the visible sources on one price axis. Logarithms and fonts use
//! the browser's native measurements; the range and margin rules live here.
use crate::projected::relative;
use std::cell::RefCell;

thread_local! {static DATA:RefCell<Vec<f64>>=const{RefCell::new(Vec::new())};}

#[no_mangle]
pub extern "C" fn autoscale_sources(count: usize) -> *mut f64 {
    DATA.with_borrow_mut(|buf| {
        buf.resize(4 + 5 * count, 0.);
        buf.as_mut_ptr()
    })
}

fn extremum(a: f64, b: f64, lower: bool) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if a == 0. && b == 0. {
        let negative = if lower {
            a.is_sign_negative() || b.is_sign_negative()
        } else {
            a.is_sign_negative() && b.is_sign_negative()
        };
        return if negative { -0. } else { 0. };
    }
    if lower {
        a.min(b)
    } else {
        a.max(b)
    }
}

fn finite_bound(a: f64, b: f64, lower: bool) -> f64 {
    match (a.is_finite(), b.is_finite()) {
        (true, true) => extremum(a, b, lower),
        (true, false) => a,
        (false, true) => b,
        (false, false) if lower => f64::NEG_INFINITY,
        _ => f64::INFINITY,
    }
}

#[no_mangle]
pub extern "C" fn autoscale_bounds(mode: u8, edge_above: f64, edge_below: f64) {
    DATA.with_borrow_mut(|data| {
        let mut low = 0.;
        let mut high = 0.;
        let mut above = 0.;
        let mut below = 0.;
        for (index, source) in data[4..].chunks_exact(5).enumerate() {
            let from = relative(source[0], source[2], mode);
            let to = relative(source[1], source[2], mode);
            (low, high) = if index == 0 {
                (from, to)
            } else {
                (finite_bound(low, from, true), finite_bound(high, to, false))
            };
            above = extremum(above, source[3], false);
            below = extremum(below, source[4], false);
        }
        data[..4].copy_from_slice(&[
            low,
            high,
            extremum(above, edge_above, false),
            extremum(below, edge_below, false),
        ]);
    });
}

#[no_mangle]
pub extern "C" fn autoscale_log_digits(difference: f64, browser_log: f64) -> f64 {
    if difference >= 1.0 || difference < 1e-15 {
        4.0
    } else {
        4.0 + browser_log.abs().ceil()
    }
}

#[no_mangle]
pub extern "C" fn price_range_merge(a: f64, b: f64, lower: bool) -> f64 {
    finite_bound(a, b, lower)
}

#[no_mangle]
pub extern "C" fn price_range_empty(low: f64, high: f64) -> bool {
    low == high || low.is_nan() || high.is_nan()
}

#[no_mangle]
pub extern "C" fn price_range_scale(value: f64, low: f64, high: f64, factor: f64) -> f64 {
    if !factor.is_finite() || high - low == 0. {
        return value;
    }
    let center = (high + low) * 0.5;
    center + (value - center) * factor
}

#[no_mangle]
pub extern "C" fn price_range_shift(value: f64, delta: f64) -> f64 {
    if delta.is_finite() { value + delta } else { value }
}

/// Tell the host which writes and price conversion to apply to a partial scale update.
/// An omitted target also exits the previous logarithmic range representation in V1.
#[no_mangle]
pub extern "C" fn price_mode_actions(old: f64, requested: f64, supplied: bool) -> u32 {
    let mut actions = 0;
    if supplied {
        actions |= 1;
        if requested == 2. || requested == 3. {
            actions |= 2;
        }
    }
    if old == 1. && requested != old {
        actions |= 4;
    } else if requested == 1. && requested != old {
        actions |= 8;
    }
    actions
}

/// Evaluate each formatter after the previous callback, which can re-enter this scale.
#[no_mangle]
pub extern "C" fn price_mode_refresh(changed: bool, old: f64, current: f64, unit: f64) -> bool {
    changed && (old == unit || current == unit)
}
