//! Horizontal geometry of the V1 main chart. Index zero is the first point
//! on the shared time scale; the right edge can extend beyond the last bar.
#[no_mangle]
pub extern "C" fn bar_x(width: f64, spacing: f64, right: f64, index: f64) -> f64 {
    width - (right - index + 0.5) * spacing - 1.0
}

#[no_mangle]
pub extern "C" fn index_at_x(width: f64, spacing: f64, right: f64, x: f64) -> f64 {
    let index = right - (width - 1.0 - x) / spacing;
    // The host rounds its fractional index to six decimals before hit testing.
    (((index * 1_000_000.0 + 0.5).floor()) / 1_000_000.0).ceil()
}

#[no_mangle]
pub extern "C" fn recent_first(total: f64, width: f64) -> f64 {
    let width = if width > 0.0 { width } else { 960.0 };
    (total - (width / 8.0).round().clamp(40.0, 160.0)).max(0.0)
}

#[no_mangle]
pub extern "C" fn recent_last(total: f64) -> f64 {
    total - 1.0 + 6.0
}

#[no_mangle]
pub extern "C" fn wheel_spacing(spacing: f64, vertical: f64, min: f64, max: f64) -> f64 {
    (spacing + (-vertical / 100.0).clamp(-1.0, 1.0) * (spacing / 10.0))
        .max(min)
        .min(max)
}

#[no_mangle]
pub extern "C" fn wheel_right(
    width: f64,
    right: f64,
    base: f64,
    spacing: f64,
    next: f64,
    x: f64,
    horizontal: f64,
    pinned: bool,
) -> f64 {
    let x = x.max(1.0).min(width);
    let at = |s: f64| ((right - (width - 1.0 - x) / s) * 1_000_000.0 + 0.5).floor() / 1_000_000.0;
    let limit = |r: f64| r.max(1.0).min(base + width / next - 2.0);
    let anchored = if pinned {
        right
    } else {
        right + (at(spacing) - at(next))
    };
    limit(limit(anchored) + (horizontal / 100.0 * 80.0) / next)
}
