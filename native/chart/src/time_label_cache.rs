//! Lightweight Charts 5.2.1 time-label cache policy. Formatting runs in the browser.
//! Copyright (c) 2026 TradingView, Inc. Apache-2.0.
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
struct Weight {
    entries: HashMap<u64, i32>,
    inserted: VecDeque<u64>,
}

#[derive(Default)]
pub(super) struct Labels {
    weights: HashMap<u64, Weight>,
    free: Vec<i32>,
    next: i32,
}

fn key(value: f64) -> u64 {
    if value.is_nan() {
        f64::NAN.to_bits()
    } else if value == 0.0 {
        0
    } else {
        value.to_bits()
    }
}

impl Labels {
    // Positive slots are hits; on a miss tell the host which old string it can release.
    // Eviction precedes formatting, including when the callback throws or reenters.
    pub fn lookup(&mut self, weight: f64, time: f64) -> i32 {
        let group = self.weights.entry(key(weight)).or_default();
        if let Some(&slot) = group.entries.get(&key(time)) {
            return slot;
        }
        if group.inserted.len() == 50 {
            let oldest = group.inserted.pop_front().unwrap();
            if let Some(slot) = group.entries.remove(&oldest) {
                self.free.push(slot);
                return -slot;
            }
        }
        0
    }

    pub fn insert(&mut self, weight: f64, time: f64) -> i32 {
        let group = self.weights.entry(key(weight)).or_default();
        let time = key(time);
        group.inserted.push_back(time);
        *group.entries.entry(time).or_insert_with(|| {
            self.free.pop().unwrap_or_else(|| {
                self.next += 1;
                self.next
            })
        })
    }
}
