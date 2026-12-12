//! Decimal tick rounding and volume units for chart series. String conversion at the
//! browser boundary retains ECMAScript's exact Number.toFixed and shortest decimal.
use std::cell::Cell;

fn round(value: f64) -> f64 {
    let floor = value.floor();
    let result = if value - floor >= 0.5 {
        floor + 1.
    } else {
        floor
    };
    if result == 0. {
        0f64.copysign(value)
    } else {
        result
    }
}

#[no_mangle]
pub extern "C" fn format_decimal_length(mut scale: f64, movement: f64) -> u32 {
    let mut digits = 0;
    if movement > 0. {
        while scale > 1. && scale.is_finite() {
            scale /= 10.;
            digits += 1;
        }
    }
    digits
}

thread_local! { static PARTS: Cell<[f64;2]> = const { Cell::new([0.;2]) }; }

fn pair(first: f64, second: f64) -> *const f64 {
    PARTS.with(|parts| {
        parts.set([first, second]);
        parts.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn format_price_parts(price: f64, base: f64) -> *const f64 {
    let value = price.abs();
    let whole = value.floor();
    if base > 1. {
        pair(whole, round(value * base) - whole * base)
    } else {
        pair(round(whole * base) / base, 0.)
    }
}

#[no_mangle]
pub extern "C" fn format_price_carry(whole: f64, fraction: f64, base: f64) -> *const f64 {
    if fraction >= base {
        pair(whole + 1., fraction - base)
    } else {
        pair(whole, fraction)
    }
}

#[no_mangle]
pub extern "C" fn format_volume_parts(value: f64, scale: f64) -> *const f64 {
    let v = value.abs();
    let (mantissa, unit) = if v < 995. {
        (v, 0.)
    } else if v < 999_995. {
        (v / 1000., 1.)
    } else if v < 999_999_995. {
        (1000. * round(v / 1000.) / 1e6, 2.)
    } else {
        (1e6 * round(v / 1e6) / 1e9, 3.)
    };
    pair(round(mantissa * scale) / scale, unit)
}

// Ties keep the first attached source, even if it is hidden. As in the chart
// model, NaN and +Infinity never replace the initial +Infinity rank.
thread_local! { static RANKS: std::cell::RefCell<Vec<f64>> = const { std::cell::RefCell::new(Vec::new()) }; }

#[no_mangle]
pub extern "C" fn format_source_ranks(count: usize) -> *mut f64 {
    RANKS.with_borrow_mut(|ranks| {
        ranks.resize(count, 0.);
        ranks.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn format_source_index() -> i32 {
    RANKS.with_borrow(|ranks| {
        let mut minimum = f64::INFINITY;
        let mut selected = -1;
        for (i, &rank) in ranks.iter().enumerate() {
            if rank < minimum {
                selected = i as i32;
                minimum = rank;
            }
        }
        selected
    })
}

#[no_mangle]
pub extern "C" fn format_axis_base(mode: u32, source_base: f64) -> f64 {
    if mode == 2 || mode == 3 {
        100.
    } else {
        round(source_base)
    }
}

// Price-scale labels choose the caller's localization callback by their unit.
// Absolute and percentage badges retain their dedicated fallback formatter in
// all scale modes, while indexed values always use the scale formatter.
#[no_mangle]
pub extern "C" fn format_axis_style(mode: u8, badge: u8) -> u8 {
    match badge {
        1 => 3, // absolute badge, using the selected series formatter
        2 => 4, // percentage badge, using the common percentage formatter
        _ => match mode {
            2 => 1,
            3 => 2,
            _ => 0,
        },
    }
}

#[no_mangle]
pub extern "C" fn format_axis_relative(price: f64, first: f64, style: u8) -> f64 {
    match style {
        1 | 4 => crate::projected::relative(price, first, 2),
        2 => crate::projected::relative(price, first, 3),
        _ => price,
    }
}

/// Precision and tick rounding used when an API caller reads a logarithmic visible range.
#[no_mangle]
pub extern "C" fn visible_range_precision(mut movement: f64) -> u32 {
    if movement >= 1.0 { return 0; }
    for digits in 0..8 {
        if (round(movement)-movement).abs() < 1e-8 { return digits; }
        movement *= 10.0;
    }
    8
}

#[no_mangle]
pub extern "C" fn visible_range_tick(price: f64, movement: f64) -> f64 {
    round(price / movement) * movement
}
