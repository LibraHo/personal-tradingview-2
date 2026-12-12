//! Color arithmetic for the chart. The browser resolves named CSS colors and
//! user-defined color spaces. Hex values and palette math stay in WASM.

/// Packed RRGGBBAA, or -1 for a non-hex color. CSS alpha is serialized to
/// at most three decimal places by the browser before reaching the chart.
#[no_mangle]
pub extern "C" fn chart_hex_color(value: u32, digits: u32) -> f64 {
    let expand = |n: u32| (n & 15) * 17;
    let rgba = match digits {
        3 | 4 => {
            let n = if digits == 3 {
                (value << 4) | 15
            } else {
                value
            };
            (expand(n >> 12) << 24) | (expand(n >> 8) << 16) | (expand(n >> 4) << 8) | expand(n)
        }
        6 => (value << 8) | 255,
        8 => value,
        _ => return -1.,
    };
    rgba as f64
}

#[no_mangle]
pub extern "C" fn chart_gray(red: f64, green: f64, blue: f64) -> f64 {
    red * 0.199 + green * 0.687 + blue * 0.114
}

#[no_mangle]
pub extern "C" fn chart_dark_text(red: f64, green: f64, blue: f64) -> bool {
    chart_gray(red, green, blue) > 160.
}

#[no_mangle]
pub extern "C" fn chart_mix(from: f64, to: f64, t: f64, alpha: bool) -> f64 {
    let v = from + t * (to - from);
    if alpha {
        (v.clamp(0., 1.) * 10000.).round() / 10000.
    } else {
        v.round().clamp(0., 255.) as u8 as f64
    }
}

/// CSS prefers a two-decimal alpha when that number round-trips to the
/// original byte. Other values use three decimals.
#[no_mangle]
pub extern "C" fn chart_css_alpha(value: u32) -> f64 {
    let fraction = value as f64 / 255.;
    let two = (fraction * 100.).round() / 100.;
    if (two * 255.).round() as u32 == value {
        two
    } else {
        (fraction * 1000.).round() / 1000.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_short_and_long_colors() {
        assert_eq!(chart_hex_color(0x34c, 3), chart_hex_color(0x3344ccff, 8));
        assert_eq!(chart_hex_color(0xa1b7, 4), chart_hex_color(0xaa11bb77, 8));
        assert_eq!(chart_hex_color(0xffffff, 6), u32::MAX as f64);
        assert_eq!(chart_hex_color(0xf, 1), -1.);
    }
    #[test]
    fn badge_contrast_and_gradient_channels() {
        assert!(chart_dark_text(0., 255., 0.));
        assert!(!chart_dark_text(255., 0., 0.));
        assert_eq!(chart_mix(255., 0., 0.5, false), 128.);
        assert_eq!(chart_mix(0., 1., 1. / 3., true), 0.3333);
    }
}
