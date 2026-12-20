//! Six fixed indicator rows. Ask the chart for x coordinates only for sampled
//! bars, then reuse a single column's vertices while the host paints in order.
use std::cell::RefCell;

const ROWS: usize = 6;
const TOP: f64 = 24.;

#[derive(Default)]
struct Pane {
    // Row y positions, current column votes, label mask, score index, gutter height.
    fields: [f64; 15],
    indices: Vec<u32>,
    // Palette, center, radius, row index. Missing data uses a small square.
    glyphs: [[f64; 5]; ROWS],
    visible: u32,
    radius: f64,
    right: f64,
}

thread_local! { static PANE: RefCell<Pane> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn six_pane_fields() -> *mut f64 {
    PANE.with_borrow_mut(|p| p.fields.as_mut_ptr())
}

#[no_mangle]
pub extern "C" fn six_pane_samples(
    count: usize,
    from: f64,
    to: f64,
    spacing: f64,
    width: f64,
    height: f64,
    hover: i32,
    rows: u32,
) -> usize {
    PANE.with_borrow_mut(|p| {
        // Reserve the caption and center the six rows independently of the price scale.
        let pitch = ((height - TOP - 2.) / ROWS as f64).clamp(0., 12.);
        let center = (height + TOP - 2.) / 2.;
        for j in 0..ROWS {
            p.fields[j] = center + (2.5 - j as f64) * pitch;
        }
        let spacing_stride = (7. / spacing).ceil();
        let stride = if spacing_stride.is_nan() {
            spacing_stride
        } else {
            spacing_stride.max(1.)
        };
        let gap = if rows & 3 == 3 {
            (p.fields[1] - p.fields[0]).abs()
        } else {
            12.
        };
        let extent = spacing * stride * 0.38;
        p.radius = if extent.is_nan() || gap.is_nan() {
            f64::NAN
        } else {
            (gap * 0.34).min(extent).clamp(1.5, 4.5)
        };
        p.right = width + p.radius;
        p.visible = 0;
        let mut labels = 0_u32;
        for j in 0..ROWS {
            let y = p.fields[j];

            if rows & (1 << j) != 0 && !(y < TOP || y > height - 3.) {
                p.visible |= 1 << j;
            }
            if rows & (1 << j) != 0 && y >= TOP && y < height - 3. {
                labels |= 1 << j;
            }
        }
        p.fields[12] = labels as f64;
        p.fields[13] = if hover < 0 {
            count as f64 - 1.
        } else {
            hover as f64
        };
        p.fields[14] = (height - 24.).max(0.);
        p.indices.clear();
        // Float-to-usize saturates negative viewport bounds at the first bar.
        let start = (from.floor() - 1.) as usize;
        let end = ((to.ceil() + 2.) as usize).min(count);
        if !from.is_nan() && !to.is_nan() {
            for i in start..end {
                // Hover selects the score only. Keep the sampling grid stable and
                // reserve a full glyph interval for the latest candle.
                let remaining = count - 1 - i;
                if remaining == 0 || (i as f64 % stride == 0. && remaining as f64 >= stride) {
                    p.indices.push(i as u32);
                }
            }
        }
        p.indices.len()
    })
}

#[no_mangle]
pub extern "C" fn six_pane_indices() -> *const u32 {
    PANE.with_borrow(|p| p.indices.as_ptr())
}

#[no_mangle]
pub extern "C" fn six_pane_glyphs() -> *const f64 {
    PANE.with_borrow(|p| p.glyphs.as_ptr().cast())
}

#[no_mangle]
pub extern "C" fn six_pane_column(x: f64, present: u32) -> usize {
    PANE.with_borrow_mut(|p| {
        if x < 56. || x > p.right {
            return 0;
        }
        let r = p.radius;
        let mut n = 0;
        for j in 0..ROWS {
            if p.visible & (1 << j) == 0 {
                continue;
            }
            let y = p.fields[j];
            let glyph = &mut p.glyphs[n];
            n += 1;
            if present & (1 << j) == 0 {
                glyph[..5].copy_from_slice(&[0., x - 1., y - 1., 2., 2.]);
                continue;
            }
            let up = p.fields[ROWS + j] == 1.;
            *glyph = [if up { 1. } else { 2. }, x, y, r, j as f64];
        }
        n
    })
}

// Reuse one input row at a time. The caller copies the flags before the next row.
thread_local! { static MOTION: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) }; }

#[no_mangle]
pub extern "C" fn six_motion_buffer(count: usize) -> *mut f64 {
    MOTION.with_borrow_mut(|v| {
        v.resize(2 * count, f64::NAN);
        v.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn six_motion(relative: bool) {
    MOTION.with_borrow_mut(|v| {
        let mut history = [0_f64; 60];
        let (mut sum, mut valid, mut prev) = (0., 0usize, f64::NAN);
        for (i, pair) in v.chunks_exact_mut(2).enumerate() {
            let gap = if relative {
                if pair[1] > 0. {
                    (pair[0] - pair[1]) / pair[1]
                } else {
                    f64::NAN
                }
            } else {
                pair[0] - pair[1]
            };
            // Never treat a cross as weakening the new color.
            let shrinking = gap.is_finite()
                && prev.is_finite()
                && (gap > 0.) == (prev > 0.)
                && valid > 0
                && prev.abs() - gap.abs() > 0.1 * sum / valid as f64;
            pair[0] = if shrinking { 1. } else { 0. };
            let slot = &mut history[i % 60];
            if i >= 60 && slot.is_finite() {
                sum -= *slot;
                valid -= 1;
            }
            *slot = gap.abs();
            if gap.is_finite() {
                sum += *slot;
                valid += 1;
            }
            prev = gap;
        }
    })
}
