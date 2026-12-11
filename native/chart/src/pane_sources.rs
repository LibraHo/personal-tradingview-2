//! Rendering order and axis selection for the main chart and indicator panes.
use std::cell::RefCell;

#[derive(Default)]
struct OrderedSources {
    ranks: Vec<f64>,
    indices: Vec<u32>,
}

thread_local! { static ORDER: RefCell<OrderedSources> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn pane_source_ranks(count: usize) -> *mut f64 {
    ORDER.with_borrow_mut(|state| {
        state.ranks.resize(count, 0.);
        state.ranks.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn pane_source_order() -> *const u32 {
    ORDER.with_borrow_mut(|state| {
        let OrderedSources { ranks, indices } = state;
        indices.clear();
        indices.extend(0..ranks.len() as u32);
        indices.sort_by(|&a, &b| {
            ranks[a as usize]
                .partial_cmp(&ranks[b as usize])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        indices.as_ptr()
    })
}

/// Keep the cached base list when promoting a hovered series has no effect.
#[no_mangle]
pub extern "C" fn pane_hover_to_top(count: usize, hovered: i32, enabled: bool) -> bool {
    enabled && hovered >= 0 && (hovered as usize + 1) < count
}

#[no_mangle]
pub extern "C" fn pane_source_destination(order: f64, count: usize) -> usize {
    order.max(0.).min(count.saturating_sub(1) as f64) as usize
}

/// 0/1 denote the two axes in preference order, 2 takes the first series' own
/// scale (possibly an overlay), -1 means no visible axis.
#[no_mangle]
pub extern "C" fn pane_price_axis(
    visible_only: bool,
    primary_visible: bool,
    secondary_visible: bool,
    primary_series: bool,
    secondary_series: bool,
    has_source: bool,
) -> i32 {
    if !visible_only {
        if primary_visible && primary_series {
            return 0;
        }
        if secondary_visible && secondary_series {
            return 1;
        }
        if has_source {
            return 2;
        }
    }
    if primary_visible {
        0
    } else if secondary_visible {
        1
    } else if visible_only {
        -1
    } else {
        0
    }
}
