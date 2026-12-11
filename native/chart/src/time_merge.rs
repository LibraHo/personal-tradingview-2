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
    series_tails: Vec<f64>,
}
thread_local! { static MERGE: RefCell<TimeMerge> = RefCell::default(); }

/// The base is absent when there are no registered series. A whitespace-only
/// series has no priced row but still contributes the logical origin.
#[no_mangle]
pub extern "C" fn series_tails(count: usize) -> *mut f64 {
    MERGE.with_borrow_mut(|m| {
        m.series_tails.resize(count, 0.);
        m.series_tails.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn series_base_index() -> f64 {
    MERGE.with_borrow(|m| {
        if m.series_tails.is_empty() {
            -1.
        } else {
            m.series_tails.iter().copied().fold(0., f64::max)
        }
    })
}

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

/// For bulk data replacement, the browser owns custom plot-row objects. The engine
/// maps each new row to a shared time group and orders the final groups once.
#[derive(Default)]
struct BatchGroups {
    prior: Vec<f64>,
    // A custom series callback may synchronously load another series on this chart.
    batches: Vec<std::collections::HashMap<u64, u32>>,
    order: Vec<u32>,
}
thread_local! { static GROUPS: RefCell<BatchGroups> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn group_prior(size: usize) -> *mut f64 {
    GROUPS.with_borrow_mut(|g| {
        g.prior.resize(size, 0.);
        g.prior.as_mut_ptr()
    })
}
fn map_key(x: f64) -> u64 {
    if x == 0. {
        0
    } else if x.is_nan() {
        f64::NAN.to_bits()
    } else {
        x.to_bits()
    }
}
#[no_mangle]
pub extern "C" fn group_begin(capacity: usize) {
    GROUPS.with_borrow_mut(|g| {
        let mut batch = std::collections::HashMap::with_capacity(capacity + g.prior.len());
        for (i, &t) in g.prior.iter().enumerate() {
            batch.insert(map_key(t), i as u32);
        }
        g.batches.push(batch);
    })
}
#[no_mangle]
pub extern "C" fn group_position(stamp: f64) -> u32 {
    GROUPS.with_borrow_mut(|g| {
        let batch = g.batches.last_mut().unwrap();
        let next = batch.len() as u32;
        *batch.entry(map_key(stamp)).or_insert(next)
    })
}
#[no_mangle]
pub extern "C" fn group_end() {
    GROUPS.with_borrow_mut(|g| g.batches.pop());
}
#[no_mangle]
pub extern "C" fn group_order() -> *const u32 {
    GROUPS.with_borrow_mut(|g| {
        g.order.clear();
        g.order.extend(0..g.prior.len() as u32);
        g.order.sort_by(|&a, &b| {
            g.prior[a as usize]
                .partial_cmp(&g.prior[b as usize])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        g.order.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn group_update_info(first: f64, last: f64, old_first: f64, old_last: f64) -> bool {
    last >= old_last && first >= old_first
}

/// Validate one public series update before changing the shared time-point map.
#[no_mangle]
pub extern "C" fn group_check_update(historical: bool, exists: bool, time: f64, last: f64) -> u8 {
    if !historical && time < last {
        2
    } else if historical && !exists {
        3
    } else {
        0
    }
}
/// 0 keeps the previous tail, 1 appends, 2 replaces and 3 removes it.
#[no_mangle]
pub extern "C" fn group_tail_action(has_last: bool, last: f64, time: f64, priced: bool) -> u8 {
    match (!has_last || time > last, priced) {
        (true, false) => 0,
        (true, true) => 1,
        (false, true) => 2,
        (false, false) => 3,
    }
}
/// Probe live indices without copying the entire series on a historical correction.
/// Negative replies encode the completed insertion index as its bitwise complement.
#[derive(Default)]
struct RowSearch {
    lo: usize,
    hi: usize,
    target: f64,
}
impl RowSearch {
    fn probe(&self) -> i32 {
        if self.lo == self.hi {
            !(self.lo as i32)
        } else {
            self.mid() as i32
        }
    }
    fn mid(&self) -> usize {
        self.lo + (self.hi - self.lo) / 2
    }
}
thread_local! {static SEARCH:RefCell<RowSearch>=RefCell::default();}
#[no_mangle]
pub extern "C" fn group_search(size: usize, target: f64) -> i32 {
    SEARCH.with_borrow_mut(|s| {
        *s = RowSearch {
            lo: 0,
            hi: size,
            target,
        };
        s.probe()
    })
}
#[no_mangle]
pub extern "C" fn group_probe(value: f64) -> i32 {
    SEARCH.with_borrow_mut(|s| {
        let mid = s.mid();
        if value < s.target {
            s.lo = mid + 1
        } else {
            s.hi = mid
        };
        s.probe()
    })
}
