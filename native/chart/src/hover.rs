//! Resolve a pane hover in its stable source order. Plugin callbacks may enter another hit test.
use std::cell::RefCell;

#[derive(Clone, Copy)]
struct Hit {
    point: bool,
    distance: f64,
}
impl Hit {
    fn wins(self, prior: Option<Hit>) -> bool {
        let Some(other) = prior else { return true };
        if self.point != other.point {
            return self.point;
        }
        self.distance < other.distance
    }
}
#[derive(Default)]
struct Hover {
    primitive: Option<Hit>,
    layer: u8,
    view: Option<Hit>,
    source: Option<Hit>,
}
thread_local! {static STACK:RefCell<Vec<Hover>>=const{RefCell::new(Vec::new())};}
fn current<T>(f: impl FnOnce(&mut Hover) -> T) -> T {
    STACK.with_borrow_mut(|s| f(s.last_mut().unwrap()))
}
#[no_mangle]
pub extern "C" fn pane_hover_begin() {
    STACK.with_borrow_mut(|s| s.push(Hover::default()))
}
#[no_mangle]
pub extern "C" fn pane_hover_end() {
    STACK.with_borrow_mut(|s| s.pop());
}
#[no_mangle]
pub extern "C" fn pane_hover_primitive(
    layer: u8,
    same_layer: bool,
    point: bool,
    distance: f64,
) -> bool {
    current(|s| {
        let hit = Hit { point, distance };
        let above = s.layer == 0 || (layer == 3 && s.layer != 3) || (layer == 2 && s.layer == 1);
        if above || same_layer && hit.wins(s.primitive) {
            s.primitive = Some(hit);
            s.layer = layer;
            true
        } else {
            false
        }
    })
}
/// Stop before this source (1), after its own views (2), or continue through lower sources (0).
#[no_mangle]
pub extern "C" fn pane_hover_boundary(owner: bool, background: bool) -> u8 {
    current(|s| {
        s.view = None;
        if s.layer == 3 {
            1
        } else if owner && s.layer != 1 {
            if background {
                2
            } else {
                1
            }
        } else {
            0
        }
    })
}
#[no_mangle]
pub extern "C" fn pane_hover_view(point: bool, distance: f64) -> bool {
    current(|s| {
        let hit = Hit { point, distance };
        if hit.wins(s.view) {
            s.view = Some(hit);
            true
        } else {
            false
        }
    })
}
#[no_mangle]
pub extern "C" fn pane_hover_source() -> bool {
    current(|s| {
        if let Some(hit) = s.view {
            if hit.wins(s.source) {
                s.source = Some(hit);
                return true;
            }
        }
        false
    })
}
#[no_mangle]
pub extern "C" fn pane_hover_index(index: f64, left: f64, right: f64) -> f64 {
    if index.is_nan() || left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        index.max(left).min(right)
    }
}
