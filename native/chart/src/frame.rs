//! Coalesce a chart's pending updates before the browser paints the next frame.
use std::cell::RefCell;

#[derive(Default)]
struct TimeQueue {
    kinds: Vec<u32>,
    order: Vec<i32>,
}
thread_local! { static QUEUE: RefCell<TimeQueue> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn frame_queue_buffer(count: usize) -> *mut u32 {
    QUEUE.with_borrow_mut(|queue| {
        queue.kinds.resize(count, 0);
        queue.kinds.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn frame_queue_merge(previous: usize) -> usize {
    QUEUE.with_borrow_mut(|queue| {
        let TimeQueue { kinds, order } = queue;
        order.clear();
        let split = previous.min(kinds.len());
        order.extend((0..split).map(|i| i as i32));
        // Each invalidation can keep at most one active inertia animation.
        let mut animation = order.iter().position(|&i| kinds[i as usize] == 5);
        for (i, &kind) in kinds.iter().enumerate().skip(split) {
            if kind > 6 {
                continue;
            }
            if let Some(index) = animation.take() {
                order.remove(index);
            }
            match kind {
                0 | 1 | 4 => {
                    order.clear();
                    order.push(i as i32);
                }
                2 | 3 => {
                    order.push(-1);
                    order.push(i as i32);
                }
                5 => {
                    animation = Some(order.len());
                    order.push(i as i32);
                }
                _ => {}
            }
        }
        order.len()
    })
}

#[no_mangle]
pub extern "C" fn frame_queue_order() -> *const i32 {
    QUEUE.with_borrow(|q| q.order.as_ptr())
}

// A full redraw raised during an axis update must replay scaling before paint.
#[no_mangle]
pub extern "C" fn frame_next(stage: u32, level: u32, pending_full: bool) -> u32 {
    match stage {
        0 if level == 3 => 1, // sync the pane DOM
        0 if level == 2 => 2,
        0 => 9,                 // cursor only
        1 => 2,                 // autoscale
        2 => 3,                 // apply time scale changes
        3 => 4,                 // update axes
        4 if pending_full => 5, // merge the deferred frame
        4 => 9,
        5 => 6, // sync again with new axis widths
        6 => 7, // autoscale again
        7 => 8, // reapply time scale changes
        8 => 9, // paint the merged frame
        _ => 0,
    }
}

// The browser owns requestAnimationFrame and its cancellation token. The bits
// describe whether to merge into a live mask and whether to request one frame.
#[no_mangle]
pub extern "C" fn frame_enqueue(pending: bool, scheduled: bool) -> u32 {
    u32::from(pending) | (u32::from(!scheduled) << 1)
}

#[no_mangle]
pub extern "C" fn frame_pane_level(global: u32, local: u32) -> u32 {
    global.max(local)
}

#[no_mangle]
pub extern "C" fn frame_scroll_progress(time: f64, start: f64, duration: f64) -> f64 {
    (time - start) / duration
}

#[no_mangle]
pub extern "C" fn frame_scroll_offset(progress: f64, source: f64, destination: f64) -> f64 {
    if progress >= 1. {
        destination
    } else {
        source + (destination - source) * progress
    }
}

// Return the index of the next animation to inspect. A renderer may enqueue a
// new frame while drawing, so this always operates on the mask just painted.
#[no_mangle]
pub extern "C" fn frame_next_animation(start: usize) -> i32 {
    QUEUE.with_borrow(|queue| {
        queue
            .kinds
            .iter()
            .enumerate()
            .skip(start)
            .find(|(_, kind)| **kind == 5)
            .map_or(-1, |(index, _)| index as i32)
    })
}

/// Price interactions request a pane redraw after movement or release. Only
/// active movement resamples the cursor. Automatic axes cannot be dragged.
#[no_mangle]
pub extern "C" fn chart_price_action(action: u32, automatic: bool) -> u32 {
    match action {
        3..=5 if automatic => 0,
        0 | 3 => 1,
        1 | 4 => 7,
        2 | 5 | 6 => 5,
        _ => 0,
    }
}

/// Low nibble is the requested redraw level. Higher bits select the payload
/// and whether the new time-axis command must first interrupt a running scroll.
#[no_mangle]
pub extern "C" fn chart_frame_request(action: u32) -> u32 {
    match action {
        0 | 4 | 6 => 2,
        1 | 5 => 2 | 16,
        2 | 3 => 2 | 16 | 32,
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn chart_hover_change(same: bool, details_equal: bool, old: bool, new: bool) -> u32 {
    if same && details_equal {
        return 0;
    }
    1 | (u32::from(old) << 1) | (u32::from(new && !same) << 2)
}

#[no_mangle]
pub extern "C" fn chart_gradient_step(value: f64) -> f64 {
    (value * 100. + 0.5).floor().clamp(0., 100.)
}

#[no_mangle]
pub extern "C" fn chart_zoom_anchor(x: f64, width: f64) -> f64 {
    if x.is_nan() || width.is_nan() {
        return f64::NAN;
    }
    x.min(width).max(1.)
}
