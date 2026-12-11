//! Horizontal geometry of the V1 main chart. Index zero is the first point
//! on the shared time scale; the right edge can extend beyond the last bar.
#[no_mangle]
pub extern "C" fn bar_x(width: f64, spacing: f64, right: f64, index: f64) -> f64 {
    width - (right - index + 0.5) * spacing - 1.0
}

#[no_mangle]
pub extern "C" fn float_index_at_x(width: f64, spacing: f64, right: f64, x: f64) -> f64 {
    let scaled = (right - (width - 1.0 - x) / spacing) * 1_000_000.0;
    let lower = scaled.floor();
    let rounded = if scaled - lower >= 0.5 {
        lower + 1.0
    } else {
        lower
    };
    rounded.copysign(scaled) / 1_000_000.0
}

#[no_mangle]
pub extern "C" fn index_at_x(width: f64, spacing: f64, right: f64, x: f64) -> f64 {
    float_index_at_x(width, spacing, right, x).ceil()
}

thread_local! { static INDICES: std::cell::RefCell<Vec<f64>> = const {std::cell::RefCell::new(Vec::new())}; }

#[no_mangle]
pub extern "C" fn index_buffer(count: usize) -> *mut f64 {
    INDICES.with_borrow_mut(|values| {
        values.resize(count, 0.0);
        values.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn project_indices(width: f64, spacing: f64, right: f64) {
    INDICES.with_borrow_mut(|values| {
        for index in values {
            *index = bar_x(width, spacing, right, *index);
        }
    })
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
    zoom_spacing(spacing, (-vertical / 100.0).clamp(-1.0, 1.0), min, max)
}

fn zoom_spacing(spacing: f64, scale: f64, min: f64, max: f64) -> f64 {
    (spacing + scale * (spacing / 10.0)).max(min).min(max)
}

// Each chart has its own WASM instance. Distances are in CSS pixels.
thread_local! { static PINCH: std::cell::Cell<(f64, f64)> = const { std::cell::Cell::new((0.0, 1.0)) }; }

#[no_mangle]
pub extern "C" fn pinch_start(dx: f64, dy: f64) {
    PINCH.set(((dx * dx + dy * dy).sqrt(), 1.0));
}

#[no_mangle]
pub extern "C" fn pinch_spacing(spacing: f64, dx: f64, dy: f64, min: f64, max: f64) -> f64 {
    let (initial, previous) = PINCH.get();
    if initial <= 0.0 {
        return spacing;
    }
    let ratio = (dx * dx + dy * dy).sqrt() / initial;
    PINCH.set((initial, ratio));
    zoom_spacing(spacing, (ratio - previous) * 5.0, min, max)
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

// A primary press remains a click until the pointer travels five CSS pixels
// (Manhattan distance). The V1 pane records the first qualifying move, then
// starts scrolling from the next distinct position.
#[derive(Clone, Copy)]
enum Drag {
    Pressed(f64, f64),
    Moved(f64, f64),
    Panning {
        anchor: f64,
        price_anchor: f64,
        offset: f64,
    },
}
thread_local! { static DRAG: std::cell::Cell<Option<Drag>> = const { std::cell::Cell::new(None) }; }

#[no_mangle]
pub extern "C" fn drag_start(x: f64, y: f64) {
    DRAG.set(Some(Drag::Pressed(x, y)));
}

#[no_mangle]
pub extern "C" fn drag_offset(x: f64, y: f64, spacing: f64, current: f64) -> f64 {
    match DRAG.get() {
        Some(Drag::Pressed(px, py)) if (x - px).abs() + (y - py).abs() >= 5.0 => {
            DRAG.set(Some(Drag::Moved(x, y)));
        }
        Some(Drag::Moved(px, py)) if x != px || y != py => {
            DRAG.set(Some(Drag::Panning {
                anchor: x,
                price_anchor: y,
                offset: current,
            }));
            return current;
        }
        Some(Drag::Panning { anchor, offset, .. }) if spacing > 0.0 => {
            return offset + (anchor - x) / spacing;
        }
        _ => {}
    }
    f64::NAN
}

#[no_mangle]
pub extern "C" fn drag_end() {
    DRAG.set(None);
}

#[no_mangle]
pub extern "C" fn drag_price_shift(y: f64, units_per_pixel: f64) -> f64 {
    match DRAG.get() {
        Some(Drag::Panning { price_anchor, .. }) => (y - price_anchor) * units_per_pixel,
        _ => 0.0,
    }
}

/// Scale each original endpoint about the captured range midpoint. The padding
/// keeps a drag through the bottom of the pane finite.
#[no_mangle]
pub extern "C" fn axis_endpoint(
    endpoint: f64,
    center: f64,
    height: f64,
    start: f64,
    current: f64,
) -> f64 {
    let padding = (height - 1.0) * 0.2;
    let scale = ((height - start + padding) / ((height - current).max(0.0) + padding)).max(0.1);
    center + (endpoint - center) * scale
}

/// Bar spacing and offsets have separate limits when either edge is pinned.
#[no_mangle]
pub extern "C" fn time_spacing_limit(
    width: f64,
    count: u32,
    bound: f64,
    lower: bool,
    fixed: bool,
) -> f64 {
    if lower {
        if fixed && count > 0 {
            width / f64::from(count)
        } else {
            bound
        }
    } else if bound > 0.0 {
        bound
    } else {
        width * 0.5
    }
}

#[no_mangle]
pub extern "C" fn time_offset_limit(
    width: f64,
    spacing: f64,
    count: u32,
    base: f64,
    lower: bool,
    fixed: bool,
) -> f64 {
    let minimum = f64::from(count.min(2));
    if lower {
        let estimate = if fixed { width / spacing } else { minimum };
        0.0 - base - 1.0 + estimate
    } else if fixed {
        0.0
    } else {
        width / spacing - minimum
    }
}

#[no_mangle]
pub extern "C" fn time_scroll_offset(start: f64, x: f64, spacing: f64, offset: f64) -> f64 {
    offset + (start - x) / spacing
}

#[no_mangle]
pub extern "C" fn time_axis_drag_spacing(width: f64, start: f64, x: f64, original: f64) -> f64 {
    let anchor = (width - start).clamp(0.0, width);
    let current = (width - x).clamp(0.0, width);
    if anchor == 0.0 || current == 0.0 {
        f64::NAN
    } else {
        original * current / anchor
    }
}

/// The scale gesture captures its start in inverted pane coordinates. Reuse
/// that value directly when scaling logarithmic or manually positioned panes.
#[no_mangle]
pub extern "C" fn pane_price_zoom(
    endpoint: f64,
    low: f64,
    high: f64,
    height: f64,
    inverted_start: f64,
    current: f64,
) -> f64 {
    let padding = (height - 1.0) * 0.2;
    let cursor = height - current;
    let ratio = (inverted_start + padding) / ((if cursor < 0.0 { 0.0 } else { cursor }) + padding);
    let ratio = if ratio < 0.1 { 0.1 } else { ratio };
    if !ratio.is_finite() || high - low == 0.0 {
        return endpoint;
    }
    let center = (high + low) * 0.5;
    center + (endpoint - center) * ratio
}

#[no_mangle]
pub extern "C" fn pane_price_pan(
    endpoint: f64,
    span: f64,
    inner: f64,
    start: f64,
    current: f64,
    inverted: bool,
) -> f64 {
    let units = span / (inner - 1.);
    let pixels = current - start;
    let shift = (if inverted { -pixels } else { pixels }) * units;
    if shift.is_finite() {
        endpoint + shift
    } else {
        endpoint
    }
}
