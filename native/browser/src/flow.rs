//! Merge overlapping OpenD snapshots without converting their decimal sequence IDs to floats.
use std::{
    cell::RefCell,
    cmp::Ordering,
    collections::{HashMap, HashSet},
};

#[derive(Clone, PartialEq, Eq)]
struct Sequence(Vec<u16>);

impl Sequence {
    fn parse(words: &[u16]) -> Option<Self> {
        (!words.is_empty() && words.iter().all(|v| (48..=57).contains(v)))
            .then(|| Self(words.to_vec()))
    }

    fn numeric_cmp(&self, other: &Self) -> Ordering {
        fn significant(s: &[u16]) -> &[u16] {
            &s[s.iter().position(|v| *v != 48).unwrap_or(s.len())..]
        }
        let a = significant(&self.0);
        let b = significant(&other.0);
        a.len().cmp(&b.len()).then_with(|| a.cmp(b))
    }
}

// V1 accepts the date/time prefix syntactically; no timezone or calendar normalization.
fn time_key(words: &[u16], seconds: bool) -> Option<u64> {
    let count = if seconds { 19 } else { 16 };
    let mut key = 0;
    for (i, &c) in words.get(..count)?.iter().enumerate() {
        let separator = match i {
            4 | 7 => b'-',
            10 => b' ',
            13 | 16 => b':',
            _ => 0,
        };
        if separator != 0 {
            if c != u16::from(separator) {
                return None;
            }
        } else if (48..=57).contains(&c) {
            if i < 16 {
                key = key * 10 + u64::from(c - 48);
            }
        } else {
            return None;
        }
    }
    Some(key)
}

struct Tick {
    seq: Sequence,
    minute: u64,
    price: f64,
    volume: f64,
    side: usize,
    index: i32,
}
impl Tick {
    fn day(&self) -> u64 {
        self.minute / 10000
    }
}

struct Bar {
    minute: u64,
    origin: i32, // nonnegative indexes a prior bar; negative indexes a new tick (-1-index)
    delta: f64,
    cvd: f64,
    changed: bool,
    levels: Vec<[f64; 4]>,
    prices: HashMap<u64, usize>,
}

fn price_key(price: f64) -> u64 {
    if price == 0.0 {
        0
    } else if price.is_nan() {
        f64::NAN.to_bits()
    } else {
        price.to_bits()
    }
}

impl Bar {
    fn new(minute: u64, origin: i32, delta: f64, changed: bool) -> Self {
        Self {
            minute,
            origin,
            delta,
            cvd: 0.0,
            changed,
            levels: Vec::new(),
            prices: HashMap::new(),
        }
    }
    fn append(&mut self, level: [f64; 4]) {
        self.prices.insert(price_key(level[0]), self.levels.len());
        self.levels.push(level);
    }
    fn update(&mut self, tick: &Tick, delta: f64) {
        let key = price_key(tick.price);
        let slot = *self.prices.entry(key).or_insert_with(|| {
            let i = self.levels.len();
            self.levels.push([tick.price, 0.0, 0.0, 0.0]);
            i
        });
        self.levels[slot][tick.side] += tick.volume;
        self.delta += delta;
    }
}

#[derive(Default)]
struct Snapshot {
    words: Vec<u16>,
    prior: Option<(u64, Sequence)>,
    ticks: Vec<Tick>,
    minutes: HashSet<u64>,
    bars: Vec<Bar>,
    by_minute: HashMap<u64, usize>,
    output: Vec<f64>,
}

impl Snapshot {
    fn tick(&self, seq_len: usize, price: f64, volume: f64, side: u8, index: i32) -> Option<Tick> {
        let seq = Sequence::parse(self.words.get(..seq_len)?)?;
        let minute = time_key(self.words.get(seq_len..)?, true)?;
        Some(Tick {
            seq,
            minute,
            price,
            volume,
            side: match side {
                1 => 1,
                2 => 2,
                _ => 3,
            },
            index,
        })
    }

    fn select(&mut self) -> u8 {
        let Some(day) = self.ticks.iter().map(Tick::day).max() else {
            return 0;
        };
        if self.prior.as_ref().is_some_and(|(old, _)| day < *old) {
            return 0;
        }
        let prior = self
            .prior
            .as_ref()
            .filter(|(old, _)| *old == day)
            .map(|p| &p.1);
        let mut overlap = false;
        self.ticks.retain(|t| {
            if t.day() != day {
                return false;
            }
            if let Some(seq) = prior {
                overlap |= t.seq == *seq;
                t.seq.numeric_cmp(seq) == Ordering::Greater
            } else {
                true
            }
        });
        if self.ticks.is_empty() {
            return 0;
        }
        self.ticks.sort_by(|a, b| a.seq.numeric_cmp(&b.seq));
        self.ticks.dedup_by(|b, a| b.seq == a.seq);
        let continuation = prior.is_some() && overlap;
        if continuation {
            self.minutes.extend(self.ticks.iter().map(|t| t.minute));
        } else {
            self.bars.clear();
            self.by_minute.clear();
        }
        if prior.is_none() {
            3
        } else if continuation {
            1
        } else {
            2
        }
    }

    fn finish(&mut self, mut cvd: f64, export: bool) -> f64 {
        let first = self.ticks[0].index;
        let last = self.ticks.last().unwrap().index;
        for t in &self.ticks {
            let &mut i = self.by_minute.entry(t.minute).or_insert_with(|| {
                self.bars.push(Bar::new(t.minute, -1 - t.index, 0.0, true));
                self.bars.len() - 1
            });
            let delta = match t.side {
                1 => t.volume,
                2 => -t.volume,
                _ => 0.0,
            };
            self.bars[i].changed = true;
            self.bars[i].update(t, delta);
            cvd += delta;
        }
        // V1 sums in arrival order, then replays in minute order, then keeps 390.
        let mut running = cvd - self.bars.iter().fold(0.0, |s, b| s + b.delta);
        self.bars.sort_by_key(|b| b.minute);
        for b in &mut self.bars {
            running += b.delta;
            b.cvd = running;
        }
        if export {
            self.output.extend([cvd, f64::from(first), f64::from(last)]);
        }
        self.bars.drain(..self.bars.len().saturating_sub(390));
        self.by_minute.clear();
        for (index, b) in self.bars.iter_mut().enumerate() {
            if export {
                self.output.extend([
                    f64::from(b.origin),
                    b.delta,
                    b.cvd,
                    if b.changed {
                        b.levels.len() as f64
                    } else {
                        -1.0
                    },
                ]);
            }
            if export && b.changed {
                for level in &b.levels {
                    self.output.extend(level);
                }
            }
            // The next poll can keep the minute and its per-price totals in WASM.
            b.origin = index as i32;
            b.changed = false;
            self.by_minute.entry(b.minute).or_insert(index);
        }
        cvd
    }
}

thread_local! { static STATE:RefCell<Snapshot> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn flow_begin(keep: bool) {
    STATE.with_borrow_mut(|s| {
        s.prior = None;
        s.ticks.clear();
        s.minutes.clear();
        if !keep {
            s.bars.clear();
            s.by_minute.clear();
        }
        s.output.clear();
    });
}

#[no_mangle]
pub extern "C" fn flow_words(len: usize) -> *mut u16 {
    STATE.with_borrow_mut(|s| {
        s.words.resize(len, 0);
        s.words.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn flow_prior(seq_len: usize) {
    STATE.with_borrow_mut(|s| {
        s.prior = s.tick(seq_len, 0.0, 0.0, 0, 0).map(|t| (t.day(), t.seq));
    })
}

#[no_mangle]
pub extern "C" fn flow_tick(seq_len: usize, price: f64, volume: f64, side: u8, index: i32) {
    STATE.with_borrow_mut(|s| {
        if let Some(t) = s.tick(seq_len, price, volume, side, index) {
            s.ticks.push(t)
        }
    });
}

#[no_mangle]
pub extern "C" fn flow_select() -> u8 {
    STATE.with_borrow_mut(Snapshot::select)
}

#[no_mangle]
pub extern "C" fn flow_prior_bar(origin: i32, delta: f64) -> bool {
    STATE.with_borrow_mut(|s| {
        let minute = time_key(&s.words, false).unwrap();
        let i = s.bars.len();
        let changed = s.minutes.contains(&minute);
        s.by_minute.entry(minute).or_insert(i);
        s.bars.push(Bar::new(minute, origin, delta, changed));
        changed
    })
}

#[no_mangle]
pub extern "C" fn flow_prior_level(price: f64, buy: f64, sell: f64, neutral: f64) {
    STATE.with_borrow_mut(|s| {
        s.bars
            .last_mut()
            .unwrap()
            .append([price, buy, sell, neutral])
    });
}

#[no_mangle]
pub extern "C" fn flow_finish(cvd: f64) -> *const f64 {
    STATE.with_borrow_mut(|s| {
        s.finish(cvd, true);
        s.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn flow_length() -> usize {
    STATE.with_borrow(|s| s.output.len())
}

#[path = "flow_card.rs"]
mod card;
