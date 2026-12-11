//! Reconcile time slots and tick weights across all series in the same chart.
use crate::time_ticks::fill_weights;
use std::cell::RefCell;

#[derive(Default)]
struct TimeMerge {
    // Previous timestamp and its weight occupy neighboring cells.
    previous: Vec<f64>,
    times: Vec<f64>,
    weights: Vec<u8>,
    first_change: i32,
    removed: Vec<u32>,
    retained: Vec<u32>,
}
thread_local! { static MERGE: RefCell<TimeMerge> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn merge_previous(count: usize) -> *mut f64 {
    MERGE.with_borrow_mut(|m| {
        m.previous.resize(count * 2, 0.);
        m.previous.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn merge_times(count: usize) -> *mut f64 {
    MERGE.with_borrow_mut(|m| {
        m.times.resize(count, 0.);
        m.times.as_mut_ptr()
    })
}
impl TimeMerge {
    fn reconcile(&mut self) {
        let prefix = self
            .previous
            .chunks_exact(2)
            .zip(&self.times)
            .take_while(|(p, t)| p[0] == **t)
            .count();
        self.first_change = if prefix == self.previous.len() / 2 && prefix == self.times.len() {
            -1
        } else {
            prefix as i32
        };
        self.weights.resize(self.times.len(), 0);
        for (weight, entry) in self.weights[..prefix]
            .iter_mut()
            .zip(self.previous.chunks_exact(2))
        {
            *weight = entry[1] as u8;
        }
        let prior = prefix.checked_sub(1).map(|i| self.times[i]);
        fill_weights(prior, &self.times[prefix..], &mut self.weights[prefix..]);
    }
    fn compact(&mut self, size: u32) {
        self.removed.sort_unstable();
        self.removed.dedup();
        self.retained.clear();
        let mut cursor = self.removed.iter().copied().peekable();
        if let Some(&first) = cursor.peek() {
            for original in first..size {
                if cursor.next_if_eq(&original).is_none() {
                    self.retained.push(original);
                }
            }
        }
    }
}
#[no_mangle]
pub extern "C" fn merge_weights() -> *const u8 {
    MERGE.with_borrow_mut(|m| {
        m.reconcile();
        m.weights.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn merge_first_change() -> i32 {
    MERGE.with_borrow(|m| m.first_change)
}
#[no_mangle]
pub extern "C" fn removed_slots(count: usize) -> *mut u32 {
    MERGE.with_borrow_mut(|m| {
        m.removed.resize(count, 0);
        m.removed.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn compact_slots(size: u32) -> *const u32 {
    MERGE.with_borrow_mut(|m| {
        m.compact(size);
        m.retained.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn compact_start() -> u32 {
    MERGE.with_borrow(|m| m.removed[0])
}
#[no_mangle]
pub extern "C" fn compact_count() -> usize {
    MERGE.with_borrow(|m| m.retained.len())
}
