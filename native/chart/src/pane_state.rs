//! Per-pane price scale membership. Axis 0 and 1 are permanent. Other axes
//! exist only while at least one series in this pane is using them.
use std::{cell::RefCell, collections::HashMap};

#[derive(Default)]
struct Registry {
    next: u32,
    panes: HashMap<u32, Pane>,
}

struct Pane {
    width: f64,
    height: f64,
    stretch: f64,
    preserve: bool,
    axes: Vec<u32>,
}

thread_local! { static PANES: RefCell<Registry> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn pane_state_create(width: f64, height: f64, stretch: f64, preserve: bool) -> u32 {
    PANES.with_borrow_mut(|store| {
        store.next += 1;
        store.panes.insert(
            store.next,
            Pane {
                width,
                height,
                stretch,
                preserve,
                axes: vec![],
            },
        );
        store.next
    })
}

#[no_mangle]
pub extern "C" fn pane_state_drop(id: u32) {
    PANES.with_borrow_mut(|store| {
        store.panes.remove(&id);
    })
}

#[no_mangle]
pub extern "C" fn pane_state_read(id: u32, field: u32) -> f64 {
    PANES.with_borrow(|store| {
        let Some(pane) = store.panes.get(&id) else {
            return 0.;
        };
        match field {
            0 => pane.width,
            1 => pane.height,
            2 => pane.stretch,
            _ => u8::from(pane.preserve) as f64,
        }
    })
}

#[no_mangle]
pub extern "C" fn pane_state_write(id: u32, field: u32, value: f64) {
    PANES.with_borrow_mut(|store| {
        if let Some(pane) = store.panes.get_mut(&id) {
            match field {
                0 => pane.width = value,
                1 => pane.height = value,
                2 => pane.stretch = value,
                _ => pane.preserve = value != 0.,
            }
        }
    })
}

#[no_mangle]
pub extern "C" fn pane_axis_insert(id: u32, axis: u32, rank: i32) -> usize {
    PANES.with_borrow_mut(|store| {
        let Some(pane) = store.panes.get_mut(&id) else {
            return 0;
        };
        let len = pane.axes.len();
        let index = if rank < 0 {
            len
        } else {
            len.min(rank as usize)
        };
        pane.axes.insert(index, axis);
        index
    })
}

/// Return the vacant overlay handle to release, or zero for a retained axis.
#[no_mangle]
pub extern "C" fn pane_axis_remove(id: u32, index: usize) -> u32 {
    PANES.with_borrow_mut(|store| {
        let Some(pane) = store.panes.get_mut(&id) else {
            return 0;
        };
        if index >= pane.axes.len() {
            return 0;
        }
        let axis = pane.axes.remove(index);
        if axis > 1 && !pane.axes.contains(&axis) {
            axis
        } else {
            0
        }
    })
}

#[no_mangle]
pub extern "C" fn pane_axis_reorder(id: u32, current: usize, requested: f64) -> usize {
    PANES.with_borrow_mut(|store| {
        let Some(pane) = store.panes.get_mut(&id) else {
            return current;
        };
        if current >= pane.axes.len() {
            return current;
        }
        let next = crate::pane_sources::pane_source_destination(requested, pane.axes.len());
        let axis = pane.axes.remove(current);
        pane.axes.insert(next, axis);
        next
    })
}

/// Bit 0 refreshes source views. Bit 1 also requests a new visible price range.
/// Forced passes include manual scales for one frame without changing their mode.
#[no_mangle]
pub extern "C" fn pane_axis_refresh(
    force: bool,
    automatic: bool,
    populated: bool,
    empty: bool,
) -> u32 {
    if !(force || automatic) {
        0
    } else if populated && !empty {
        3
    } else {
        1
    }
}
