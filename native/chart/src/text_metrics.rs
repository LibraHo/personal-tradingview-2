//! FIFO measurement caches for chart axes. Keys are ECMAScript UTF-16 strings.
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
};

#[derive(Default)]
struct Cache {
    capacity: usize,
    keys: HashMap<Vec<u16>, i32>,
    sequence: VecDeque<Vec<u16>>,
    free: Vec<i32>,
    next: i32,
}
#[derive(Default)]
struct Registry {
    caches: HashMap<u32, Cache>,
    next: u32,
    input: Vec<u16>,
}
thread_local! { static REGISTRY:RefCell<Registry>=RefCell::default(); }

#[no_mangle]
pub extern "C" fn metrics_create(capacity: usize) -> u32 {
    REGISTRY.with_borrow_mut(|s| {
        s.next = s
            .next
            .checked_add(1)
            .expect("metric cache handles exhausted");
        s.caches.insert(
            s.next,
            Cache {
                capacity,
                ..Default::default()
            },
        );
        s.next
    })
}
#[no_mangle]
pub extern "C" fn metrics_drop(id: u32) {
    REGISTRY.with_borrow_mut(|s| {
        s.caches.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn metrics_reset(id: u32) {
    REGISTRY.with_borrow_mut(|s| {
        let cache = s.caches.get_mut(&id).unwrap();
        *cache = Cache {
            capacity: cache.capacity,
            ..Default::default()
        };
    })
}
#[no_mangle]
pub extern "C" fn metrics_key(count: usize) -> *mut u16 {
    REGISTRY.with_borrow_mut(|s| {
        s.input.resize(count, 0);
        s.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn metrics_lookup(id: u32) -> i32 {
    REGISTRY.with_borrow_mut(|s| {
        let c = s.caches.get_mut(&id).unwrap();
        if let Some(&entry) = c.keys.get(s.input.as_slice()) {
            return entry;
        }
        // The oldest entry is released before Canvas is called, even when the
        // new measurement throws or returns zero width for nonempty text.
        if c.sequence.len() == c.capacity {
            if let Some(slot) = c.sequence.pop_front().and_then(|key| c.keys.remove(&key)) {
                c.free.push(slot);
                return -slot;
            }
        }
        0
    })
}
#[no_mangle]
pub extern "C" fn metrics_insert(id: u32) -> i32 {
    REGISTRY.with_borrow_mut(|s| {
        let c = s.caches.get_mut(&id).unwrap();
        c.sequence.push_back(s.input.clone());
        *c.keys.entry(s.input.clone()).or_insert_with(|| {
            c.free.pop().unwrap_or_else(|| {
                c.next += 1;
                c.next
            })
        })
    })
}
#[no_mangle]
pub extern "C" fn metrics_mid(ascent: f64, descent: f64) -> f64 {
    let valid = |v: f64| if v == 0. || v.is_nan() { 0. } else { v };
    (valid(ascent) - valid(descent)) / 2.
}
