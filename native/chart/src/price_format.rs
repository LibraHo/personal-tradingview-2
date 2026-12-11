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
