//! Reconcile pane widgets in display order and retain independent separator drag anchors.
use crate::pane_layout::{pane_drag_top, pane_drag_unit};
use std::cell::RefCell;
#[derive(Default)]
struct Separator {
    enabled: bool,
    drag: Option<Drag>,
}
struct Drag {
    top: f64,
    total: f64,
    unit: f64,
    y: f64,
}
thread_local! {
    static PLAN: RefCell<Vec<[u32;2]>> = const { RefCell::new(Vec::new()) };
    static SEPARATORS: RefCell<Vec<Option<Separator>>> = const { RefCell::new(Vec::new()) };
}

// Each operation names the model pane index. Retire trailing widgets in reverse order, insert
// each separator before its lower pane, then rebind all retained widgets to the current model.
#[no_mangle]
pub extern "C" fn pane_widget_plan(current: u32, target: u32) -> *const u32 {
    PLAN.with_borrow_mut(|ops| {
        ops.clear();
        for i in (target..current).rev() {
            ops.push([0, i]);
            if i > 0 {
                ops.push([1, i - 1]);
            }
        }
        for i in current..target {
            ops.push([2, i]);
            if i > 0 {
                ops.push([3, i - 1]);
            }
            ops.push([4, i]);
        }
        for i in 0..target {
            ops.push([5, i]);
        }
        ops.as_ptr().cast()
    })
}
#[no_mangle]
pub extern "C" fn pane_widget_plan_size() -> usize {
    PLAN.with_borrow(Vec::len)
}

#[no_mangle]
pub extern "C" fn pane_separator_create() -> usize {
    SEPARATORS.with_borrow_mut(|s| {
        if let Some(i) = s.iter().position(Option::is_none) {
            s[i] = Some(Separator::default());
            i
        } else {
            s.push(Some(Separator::default()));
            s.len() - 1
        }
    })
}
#[no_mangle]
pub extern "C" fn pane_separator_destroy(id: usize) {
    SEPARATORS.with_borrow_mut(|s| s[id] = None);
}
#[no_mangle]
pub extern "C" fn pane_separator_enable(id: usize, enabled: bool) -> i32 {
    SEPARATORS.with_borrow_mut(|s| {
        let state = s[id].as_mut().unwrap();
        if state.enabled == enabled {
            return 0;
        }
        state.enabled = enabled;
        if enabled {
            1
        } else {
            -1
        }
    })
}
#[no_mangle]
pub extern "C" fn pane_separator_begin(
    id: usize,
    top: f64,
    bottom: f64,
    height: f64,
    y: f64,
) -> bool {
    SEPARATORS.with_borrow_mut(|s| {
        let state = s[id].as_mut().unwrap();
        let total = top + bottom;
        let unit = pane_drag_unit(total, height);
        if !state.enabled || unit.is_nan() {
            return false;
        }
        state.drag = Some(Drag {
            top,
            total,
            unit,
            y,
        });
        true
    })
}
#[no_mangle]
pub extern "C" fn pane_separator_dragging(id: usize) -> bool {
    SEPARATORS.with_borrow(|s| s[id].as_ref().unwrap().drag.is_some())
}
#[no_mangle]
pub extern "C" fn pane_separator_weight(id: usize, y: f64, lower: bool) -> f64 {
    SEPARATORS.with_borrow(|s| {
        let Some(d) = &s[id].as_ref().unwrap().drag else {
            return f64::NAN;
        };
        let top = pane_drag_top(d.top, d.total, d.unit, y - d.y);
        if lower {
            d.total - top
        } else {
            top
        }
    })
}
#[no_mangle]
pub extern "C" fn pane_separator_end(id: usize) -> bool {
    SEPARATORS.with_borrow_mut(|s| {
        let state = s[id].as_mut().unwrap();
        state.enabled && state.drag.take().is_some()
    })
}
