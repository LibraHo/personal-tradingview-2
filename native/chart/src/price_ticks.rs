//! Price-axis tick spacing and placement, based on Lightweight Charts 5.2.1.
//! Copyright TradingView, Apache-2.0. The host supplies screen coordinates and
//! the decimal order computed by the browser's Math.log10/Math.pow.
use std::cell::RefCell;

const EPS: f64 = 1e-14;
const DECIMAL: [f64; 3] = [2.0, 2.5, 2.0];
const ORDERS: [[f64; 3]; 3] = [DECIMAL, [2.0, 2.0, 2.5], [2.5, 2.0, 2.0]];

fn decimal(base: f64) -> bool {
    if base < 0.0 {
        return false;
    }
    if base > 1e18 {
        return true;
    }
    let mut rest = base;
    while rest > 1.0 {
        if rest % 10.0 != 0.0 {
            return false;
        }
        rest /= 10.0;
    }
    true
}

fn span_for_order(
    initial: f64,
    target: f64,
    minimum: f64,
    order: &[f64],
    fractional: &[f64],
) -> f64 {
    let mut span = initial;
    for divisor in order.iter().cycle() {
        if !(span > minimum + EPS && target * divisor - span <= EPS && 1.0 - span <= EPS) {
            break;
        }
        span /= divisor;
    }
    if span <= minimum + EPS {
        span = minimum;
    }
    span = span.max(1.0);
    if (span - 1.0).abs() < EPS {
        for divisor in fractional.iter().cycle() {
            if !(target * divisor - span <= EPS && span > minimum + EPS) {
                break;
            }
            span /= divisor;
        }
    }
    span
}

#[no_mangle]
pub extern "C" fn price_tick_span(base: f64, initial: f64, target: f64) -> f64 {
    if !initial.is_finite() {
        return initial;
    }
    let minimum = if base == 0.0 { 0.0 } else { 1.0 / base };
    let mut factors = [0.0; 102];
    let fractional = if decimal(base) {
        &DECIMAL[..]
    } else {
        let mut rest = base;
        let mut count = 0;
        while rest != 1.0 {
            factors[count] = 2.0;
            count += 1;
            if rest % 2.0 == 0.0 {
                rest /= 2.0;
            } else if rest % 5.0 == 0.0 {
                factors[count] = 2.5;
                count += 1;
                rest /= 5.0;
            } else {
                return f64::NAN;
            }
            if count > 100 {
                return f64::NAN;
            }
        }
        &factors[..count]
    };
    ORDERS
        .iter()
        .map(|order| span_for_order(initial, target, minimum, order, fractional))
        .fold(f64::INFINITY, f64::min)
}

struct Ticks {
    current: f64,
    low: f64,
    span: f64,
    minimum: f64,
    maximum: f64,
    separation: f64,
    previous: Option<f64>,
}

// A formatter may synchronously redraw a second axis. Each active pass has
// its own cursor until the host's finally block releases it.
thread_local! {static PASSES: RefCell<Vec<Ticks>> = const { RefCell::new(Vec::new()) };}

#[no_mangle]
pub extern "C" fn price_ticks_begin(
    high: f64,
    low: f64,
    span: f64,
    minimum: f64,
    maximum: f64,
    separation: f64,
) {
    let mut remainder = high % span;
    if remainder < 0.0 {
        remainder += span;
    }
    PASSES.with_borrow_mut(|stack| {
        stack.push(Ticks {
            current: high - remainder,
            low,
            span,
            minimum,
            maximum,
            separation,
            previous: None,
        })
    });
}

#[no_mangle]
pub extern "C" fn price_tick_value() -> f64 {
    PASSES.with_borrow(|stack| {
        stack
            .last()
            .filter(|s| s.current > s.low)
            .map_or(f64::NAN, |s| s.current)
    })
}

#[no_mangle]
pub extern "C" fn price_tick_accept(y: f64) -> bool {
    PASSES.with_borrow_mut(|stack| {
        let s = stack.last_mut().unwrap();
        if s.previous.is_some_and(|p| (p - y).abs() < s.separation)
            || y < s.minimum
            || y > s.maximum
        {
            return false;
        }
        s.previous = Some(y);
        true
    })
}

#[no_mangle]
pub extern "C" fn price_tick_advance(new_span: f64) {
    PASSES.with_borrow_mut(|stack| {
        let s = stack.last_mut().unwrap();
        if new_span.is_finite() {
            s.span = new_span;
        }
        let next = s.current - s.span;
        // Beyond the precision of f64 a subtract can round to the same value.
        s.current = if next < s.current { next } else { s.low };
    })
}

#[no_mangle]
pub extern "C" fn price_ticks_end() {
    PASSES.with_borrow_mut(|s| s.pop());
}

// Edge labels round toward zero even below zero. Keep them separate from
// the floor-based grid used for the ordinary marks.
#[no_mangle]
pub extern "C" fn boundary_price(price: f64, span: f64) -> f64 {
    price - price % span.max(0.1)
}

#[no_mangle]
pub extern "C" fn price_edge_collisions(
    first: f64,
    last: f64,
    top: f64,
    bottom: f64,
    span_px: f64,
) -> u8 {
    u8::from(first - top < span_px / 2.0) | (u8::from(bottom - last < span_px / 2.0) << 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decimal_fractional_and_invalid_bases() {
        assert_eq!(price_tick_span(100., 10., 0.008), 0.01);
        assert_eq!(price_tick_span(32., 10., 0.05), 0.0625);
        assert_eq!(price_tick_span(100., 100., 12.), 20.);
        assert!(price_tick_span(3., 10., 0.25).is_nan());
    }
    #[test]
    fn clip_and_skip_crowded_marks() {
        price_ticks_begin(-1., -11., 2., 1., 9., 3.);
        assert_eq!(price_tick_value(), -2.);
        assert!(!price_tick_accept(0.));
        price_tick_advance(f64::NAN);
        assert_eq!(price_tick_value(), -4.);
        assert!(price_tick_accept(4.));
        assert!(!price_tick_accept(6.));
        price_ticks_begin(2., 0., 1., 0., 2., 1.);
        assert_eq!(price_tick_value(), 2.);
        price_ticks_end();
        assert_eq!(price_tick_value(), -4.);
        price_ticks_end();
    }
}

// Logical bounds and text margins are computed together for one rebuild.
// NaN propagates from either endpoint as it does in Math.min/Math.max.
thread_local! {static LAYOUT: std::cell::Cell<[f64;4]> = const {std::cell::Cell::new([0.;4])};}

#[no_mangle]
pub extern "C" fn price_tick_layout(bottom: f64, top: f64, height: f64, inset: f64) -> *const f64 {
    let (high, low) = if top.is_nan() || bottom.is_nan() {
        (f64::NAN, f64::NAN)
    } else {
        (top.max(bottom), top.min(bottom))
    };
    LAYOUT.with(|out| {
        out.set([high, low, inset, height - 1. - inset]);
        out.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn price_tick_edges(
    span: f64,
    low: f64,
    high: f64,
    minimum: f64,
    maximum: f64,
) -> bool {
    minimum - low < span && high - maximum < span
}
