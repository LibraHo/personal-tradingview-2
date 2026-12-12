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

/// Each chart owns a stack of edits. A custom plot callback may replace a
/// second series synchronously. A nested edit cannot reuse the outer map.
#[derive(Default)]
struct Batch {
    positions: std::collections::HashMap<u64, u32>,
    keys: Vec<f64>,
    occupied: Vec<bool>,
    changed: bool,
}
impl Batch {
    fn from_snapshot(snapshot: &[f64], capacity: usize, changed: bool) -> Self {
        let size = snapshot.len() / 2 + capacity;
        let mut batch = Self {
            positions: std::collections::HashMap::with_capacity(size),
            keys: Vec::with_capacity(size),
            occupied: Vec::with_capacity(size),
            changed,
        };
        for entry in snapshot.chunks_exact(2) {
            batch
                .positions
                .insert(map_key(entry[0]), batch.keys.len() as u32);
            batch.keys.push(entry[0]);
            batch.occupied.push(entry[1] > 0.);
        }
        batch
    }
    fn row(&mut self, stamp: f64) -> u32 {
        let index = self.keys.len() as u32;
        let position = *self.positions.entry(map_key(stamp)).or_insert(index);
        if position == index {
            self.changed = true;
            self.keys.push(stamp);
            self.occupied.push(true);
        } else {
            // Whitespace belongs to the time scale even without an OHLC row.
            self.occupied[position as usize] = true;
        }
        position
    }
}
#[derive(Default)]
struct BatchGroups {
    snapshot: Vec<f64>,
    batches: Vec<Batch>,
    order: Vec<u32>,
    retained: usize,
}
thread_local! { static GROUPS: RefCell<BatchGroups> = RefCell::default(); }

fn map_key(x: f64) -> u64 {
    if x == 0. {
        0
    } else if x.is_nan() {
        f64::NAN.to_bits()
    } else {
        x.to_bits()
    }
}

/// Snapshot pairs are (timestamp, remaining member count) after detaching the
/// previous series. Object references stay in the host at these same offsets.
#[no_mangle]
pub extern "C" fn group_snapshot(size: usize) -> *mut f64 {
    GROUPS.with_borrow_mut(|g| {
        g.snapshot.resize(size * 2, 0.);
        g.snapshot.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn group_begin(capacity: usize, changed: bool) {
    GROUPS.with_borrow_mut(|g| {
        g.batches
            .push(Batch::from_snapshot(&g.snapshot, capacity, changed));
    })
}
#[no_mangle]
pub extern "C" fn group_position(stamp: f64) -> u32 {
    GROUPS.with_borrow_mut(|g| g.batches.last_mut().unwrap().row(stamp))
}
#[no_mangle]
pub extern "C" fn group_end() {
    GROUPS.with_borrow_mut(|g| g.batches.pop());
}

/// Return sorted surviving object offsets followed by the orphan offsets.
/// The sorted keys stay in WASM for the weight and prefix reconciliation.
#[no_mangle]
pub extern "C" fn group_finish(resync: bool) -> i32 {
    GROUPS.with_borrow_mut(|g| {
        let batch = g.batches.last_mut().unwrap();
        if resync {
            // A nested edit can add, remove or re-order time groups.
            *batch = Batch::from_snapshot(&g.snapshot, 0, true);
        }
        if !batch.changed && batch.occupied.iter().all(|v| *v) {
            return -1;
        }
        g.order.clear();
        let indices = 0..batch.keys.len() as u32;
        g.order
            .extend(indices.clone().filter(|&i| batch.occupied[i as usize]));
        g.order.sort_by(|&a, &b| {
            batch.keys[a as usize]
                .partial_cmp(&batch.keys[b as usize])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        g.retained = g.order.len();
        MERGE.with_borrow_mut(|m| {
            m.times.clear();
            m.times
                .extend(g.order.iter().map(|&i| batch.keys[i as usize]));
        });
        g.order
            .extend(indices.filter(|&i| !batch.occupied[i as usize]));
        g.retained as i32
    })
}
#[no_mangle]
pub extern "C" fn group_order() -> *const u32 {
    GROUPS.with_borrow(|g| g.order.as_ptr())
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
    } else if !historical && exists && time == last {
        1 // Same bar. The host may have a custom conflation callback.
    } else {
        0
    }
}
/// 0 keeps the previous tail, 1 appends, 2 replaces and 3 removes it.
/// Historical corrections assign (4) or remove (5) at the first index at
/// or beyond the target. They never advance the live update boundary.
#[no_mangle]
pub extern "C" fn group_edit(
    historical: bool,
    known: bool,
    has_last: bool,
    last: f64,
    time: f64,
    priced: bool,
) -> u8 {
    if historical {
        return if !known {
            0
        } else if priced {
            4
        } else {
            5
        };
    }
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
