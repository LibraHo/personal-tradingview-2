//! Drawings use the shared timeline. Interpolate between available bars and use
//! the selected period only outside it, where the chart has no timestamp.
#[no_mangle]
pub extern "C" fn drawing_x(
    time: f64,
    ta: f64,
    xa: f64,
    tb: f64,
    xb: f64,
    step: f64,
    spacing: f64,
) -> f64 {
    if time <= ta {
        xa + (time - ta) / step * spacing
    } else if time >= tb {
        xb + (time - tb) / step * spacing
    } else {
        xa + (xb - xa) * (time - ta) / (tb - ta)
    }
}

// JavaScript Math.round resolves half-way values toward positive infinity.
fn nearest(value: f64) -> f64 {
    let lower = value.floor();
    if value - lower >= 0.5 {
        lower + 1.0
    } else {
        lower
    }
}

#[no_mangle]
pub extern "C" fn drawing_time(
    x: f64,
    ta: f64,
    xa: f64,
    tb: f64,
    xb: f64,
    step: f64,
    spacing: f64,
) -> f64 {
    if x < xa {
        (ta + nearest((x - xa) / spacing) * step).max(1.0)
    } else if x > xb {
        tb + nearest((x - xb) / spacing) * step
    } else if (x - xa).abs() <= (x - xb).abs() {
        ta
    } else {
        tb
    }
}

#[no_mangle]
pub extern "C" fn valid_endpoint(time: f64, price: f64, other_time: f64) -> bool {
    time.is_finite() && time > 0.0 && time != other_time && price.is_finite() && price > 0.0
}

#[no_mangle]
pub extern "C" fn endpoint_hit(x: f64, y: f64, ax: f64, ay: f64, bx: f64, by: f64) -> i32 {
    let a = (x - ax).hypot(y - ay);
    let b = (x - bx).hypot(y - by);
    if b <= 12.0 && (a.is_nan() || b <= a) {
        1
    } else if a <= 12.0 {
        0
    } else {
        -1
    }
}

#[no_mangle]
pub extern "C" fn ray_y(x: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    ay + (x - ax) * ((by - ay) / (bx - ax))
}

// Distance to the V1 drawing selection regions, measured in CSS pixels.
#[no_mangle]
pub extern "C" fn ray_distance(
    x: f64,
    y: f64,
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    left: bool,
    right: bool,
) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let length = dx * dx + dy * dy;
    if length == 0.0 {
        return f64::INFINITY;
    }
    let projection = ((x - ax) * dx + (y - ay) * dy) / length;
    let t = projection.clamp(
        if left { f64::NEG_INFINITY } else { 0.0 },
        if right { f64::INFINITY } else { 1.0 },
    );
    (x - (ax + t * dx)).hypot(y - (ay + t * dy))
}

#[no_mangle]
pub extern "C" fn measure_distance(x: f64, y: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    if [x, y, ax, ay, bx, by].iter().any(|v| v.is_nan()) {
        return f64::NAN;
    }
    let dx = (ax.min(bx) - x).max(x - ax.max(bx)).max(0.0);
    let dy = (ay.min(by) - y).max(y - ay.max(by)).max(0.0);
    dx.hypot(dy)
}

#[no_mangle]
pub extern "C" fn nearer_drawing(distance: f64, best: f64) -> bool {
    distance <= 10.0 && distance < best
}

#[no_mangle]
pub extern "C" fn level_distance(y: f64, level: f64) -> f64 {
    (level - y).abs()
}

// Browser font metrics come from Canvas; the engine chooses the line breaks
// and keeps the label rectangle inside the price pane.
#[no_mangle]
pub extern "C" fn measure_rows(horizontal: bool, width: f64, full: f64, dates: f64) -> u32 {
    if !horizontal || full + 12.0 <= width {
        1
    } else if dates + 12.0 <= width {
        2
    } else {
        3
    }
}

#[no_mangle]
pub extern "C" fn measure_visible(
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    width: f64,
    height: f64,
) -> bool {
    !(ax.max(bx) < 0.0 || ax.min(bx) > width || ay.max(by) < 0.0 || ay.min(by) > height)
}

#[cfg(target_arch = "wasm32")]
thread_local! { static MEASURE_BOX: std::cell::Cell<[f64; 4]> = const { std::cell::Cell::new([0.0; 4]) }; }

#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn measure_box(
    horizontal: bool,
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    width: f64,
    height: f64,
    text_width: f64,
    rows: u32,
) -> *const f64 {
    let w = width.min(text_width + 12.0);
    let h = f64::from(rows) * 16.0 + 4.0;
    let x = if horizontal {
        (ax + bx - w) / 2.0
    } else {
        ax + 8.0
    };
    let y = if horizontal {
        ay - h - 4.0
    } else {
        (ay + by - h) / 2.0
    };
    MEASURE_BOX.with(|bounds| {
        bounds.set([x.min(width - w).max(0.0), y.min(height - h).max(0.0), w, h]);
        bounds.as_ptr().cast()
    })
}
