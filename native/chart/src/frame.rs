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
