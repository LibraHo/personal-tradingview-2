//! Group adjacent extended-hours bars on the same trading date. Each visible
//! group is painted once so translucent fills do not overlap at bar edges.
use std::cell::RefCell;

#[link(wasm_import_module = "canvas")]
extern "C" {
    fn rect(kind: u32, x: f64, y: f64, w: f64, h: f64);
}

#[derive(Default)]
struct Tint {
    half_spacing: f64,
    width: f64,
    height: f64,
    span: Option<(u32, f64, f64)>,
}

impl Tint {
    fn flush(&mut self) {
        if let Some((kind, left, right)) = self.span.take() {
            unsafe { rect(kind, left, 0.0, right - left, self.height) };
        }
    }

    fn bar(&mut self, kind: u32, x: f64, same_date: bool) {
        let left = x - self.half_spacing;
        let right = x + self.half_spacing;
        if kind == 0 || !x.is_finite() || right <= 0.0 || left >= self.width {
            self.flush();
            return;
        }
        let right = right.min(self.width);
        if let Some((previous, _, end)) = &mut self.span {
            if *previous == kind && same_date {
                *end = right;
                return;
            }
        }
        self.flush();
        self.span = Some((kind, left.max(0.0), right));
    }
}

thread_local! { static TINT: RefCell<Tint> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn session_begin(spacing: f64, width: f64, height: f64) {
    TINT.with_borrow_mut(|s| {
        *s = Tint {
            half_spacing: spacing * 0.5,
            width,
            height,
            span: None,
        }
    });
}

#[no_mangle]
pub extern "C" fn session_bar(kind: u32, x: f64, same_date: bool) {
    TINT.with_borrow_mut(|s| s.bar(kind, x, same_date));
}

#[no_mangle]
pub extern "C" fn session_end() {
    TINT.with_borrow_mut(Tint::flush);
}

thread_local! {static KDJ_EDGES:RefCell<[f64;2]>=const{RefCell::new([0.;2])};}
/// Clip an already confirmed indicator segment in media coordinates.
#[no_mangle]
pub extern "C" fn kdj_band_edges(start: f64, end: f64, half: f64, width: f64) -> *const f64 {
    let lower = start - half;
    let upper = end + half;
    let left = if lower.is_nan() { lower } else { lower.max(0.) };
    let right = if width.is_nan() || upper.is_nan() {
        f64::NAN
    } else {
        width.min(upper)
    };
    if right <= left {
        return std::ptr::null();
    }
    KDJ_EDGES.with_borrow_mut(|b| {
        *b = [left, right - left];
        b.as_ptr()
    })
}
