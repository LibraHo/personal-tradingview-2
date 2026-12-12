//! Allocate the chart surface and distribute requested pane heights.
use std::cell::RefCell;

thread_local! { static BUFFER: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) }; }

#[no_mangle]
pub extern "C" fn pane_layout_buffer(length: usize) -> *mut f64 {
    BUFFER.with_borrow_mut(|b| {
        b.resize(length, 0.0);
        b.as_mut_ptr()
    })
}

fn maximum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

#[no_mangle]
pub extern "C" fn pane_layout(width: f64, height: f64, separators: usize, ratio: f64, visible: u8) {
    BUFFER.with_borrow_mut(|b| {
        // Header: axis minimums, measured time height and three spare slots.
        // Each pane contributes stretch, measured left and measured right widths.
        let (axes, rows) = b.split_at_mut(7);
        let mut total_stretch = 0.;
        let count = rows.len() / 3;
        for i in 0..count {
            let weight = rows[3 * i];
            total_stretch += weight;
            axes[0] = maximum(axes[0], rows[3 * i + 1]);
            axes[1] = maximum(axes[1], rows[3 * i + 2]);
            rows[i] = weight;
        }
        axes[2] = maximum(axes[2], axes[3]);
        for (i, size) in axes[..3].iter_mut().enumerate() {
            if visible & (1 << i) == 0 {
                *size = 0.;
            } else {
                *size += *size % 2.0;
            }
        }
        axes[3] = maximum(width - axes[0] - axes[1], 0.0);
        // A hidden time row must also give both corner canvases back their space.
        if visible & 4 != 0 {
            axes[4] = axes[3];
            axes[5] = axes[0];
            axes[6] = axes[1];
        } else {
            axes[4..].fill(0.);
        }
        let weights = &mut rows[..count];
        let available = maximum(height - (separators as f64 + axes[2]), 0.0);
        let unit = available / total_stretch;
        let mut used = 0.0;
        let len = weights.len();
        for (i, pane) in weights.iter_mut().enumerate() {
            let pixels = if i + 1 == len {
                ((available - used) * ratio).ceil()
            } else {
                (*pane * unit * ratio).round()
            };
            *pane = maximum(pixels / ratio, 2.0);
            used += *pane;
        }
    });
}

#[no_mangle]
pub extern "C" fn pane_request_height(target: usize, requested: f64) {
    BUFFER.with_borrow_mut(|b| {
        let n = b.len() / 2;
        let (heights, weights) = b.split_at_mut(n);
        let height: f64 = heights.iter().sum();
        let factor = weights.iter().sum::<f64>() / height;
        let limit = height - 30.0 * (n - 1) as f64;
        let bound = |v| {
            if limit.is_nan() || f64::is_nan(v) {
                f64::NAN
            } else {
                limit.min(v.max(30.0))
            }
        };
        let goal = bound(requested);
        weights[target] = goal * factor;
        let mut change = goal - heights[target];
        let mut others = n - 1;
        for (i, &old) in heights.iter().enumerate() {
            if i == target {
                continue;
            }
            let next = bound(old - change / others as f64);
            change -= old - next;
            others -= 1;
            weights[i] = next * factor;
        }
    });
}

#[no_mangle]
pub extern "C" fn pane_drag_unit(total: f64, height: f64) -> f64 {
    let factor = total / height;
    if total <= 2.0 * (30.0 * factor) {
        f64::NAN
    } else {
        factor
    }
}

#[no_mangle]
pub extern "C" fn pane_drag_top(top: f64, total: f64, unit: f64, delta: f64) -> f64 {
    let limit = 30.0 * unit;
    maximum(top + delta * unit, limit).min(total - limit)
}
