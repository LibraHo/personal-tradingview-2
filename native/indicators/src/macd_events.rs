//! Confirmed MACD events. Top and bottom waves use the same polarity-adjusted comparisons.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Event {
    pub index: u32,
    pub side: u32, // top=0, bottom=1
    pub kind: u32, // dull, formed, cleared, divergence, near cross
}
impl Event {
    fn at(index: usize, side: usize, kind: u32) -> Self {
        Self {
            index: index as u32,
            side: side as u32,
            kind,
        }
    }
}
fn sign(side: usize) -> f64 {
    if side == 0 {
        1.
    } else {
        -1.
    }
}
fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

pub fn divergences(rows: &[[f64; 3]]) -> Vec<Event> {
    let mut events = Vec::new();
    let mut previous = [None; 2];
    let mut valid = 0;
    for (i, row) in rows.iter().enumerate() {
        if !row.iter().all(|v| v.is_finite()) {
            previous = [None; 2];
            valid = 0;
            continue;
        }
        valid += 1;
        if valid < 5 {
            continue;
        }
        let pivot = i - 2;
        for (side, reference) in previous.iter_mut().enumerate() {
            let s = sign(side);
            let (price, level) = (s * rows[pivot][side], s * rows[pivot][2]);
            if ![pivot - 2, pivot - 1, pivot + 1, pivot + 2]
                .iter()
                .all(|&n| price > s * rows[n][side] && level > s * rows[n][2])
            {
                continue;
            }
            if reference.is_some_and(|(p, d)| price > p && level < d) {
                events.push(Event::at(i, side, 3));
            }
            *reference = Some((price, level));
        }
    }
    events
}

pub fn near_cross(rows: &[[f64; 3]]) -> Vec<Event> {
    let mut events = Vec::new();
    let (mut direction, mut previous, mut peak) = (0, 0., 0.);
    for (i, row) in rows.iter().take(rows.len().saturating_sub(1)).enumerate() {
        let v = row[0];
        if !v.is_finite() {
            direction = 0;
            continue;
        }
        let next = if v > 0. {
            1
        } else if v < 0. {
            -1
        } else {
            0
        };
        let gap = v.abs();
        if direction == 0 || (next != 0 && next != direction) {
            direction = next;
            peak = gap;
        } else if gap > previous {
            if peak > 0. && previous <= peak * 0.30 {
                events.push(Event::at(i, usize::from(direction > 0), 4));
            }
            peak = gap;
        }
        previous = gap;
    }
    events
}

#[derive(Clone, Copy)]
struct Wave {
    side: usize,
    price: f64,
    level: f64,
    count: usize,
    formed: bool,
}

/// Each row contains close, histogram, and its host-rounded (two significant
/// digits) DIF. A non-finite close or histogram marks a gap in all wave state.
pub fn structure(rows: &[[f64; 3]]) -> Vec<Event> {
    detect(rows, false)
}

// The chart may opt into stricter confirmation without changing scanner events.
fn detect(rows: &[[f64; 3]], strict: bool) -> Vec<Event> {
    let mut turns = [0u8; 2];
    let mut events = Vec::new();
    let mut refs = [[None; 2]; 2];
    let mut pending: [Option<f64>; 2] = [None; 2];
    let mut wave: Option<Wave> = None;
    let mut previous = None;
    let mut first = true;
    for (i, &[close, h, value]) in rows.iter().enumerate() {
        if !close.is_finite() || !h.is_finite() {
            refs = [[None; 2]; 2];
            pending = [None; 2];
            turns = [0; 2];
            wave = None;
            previous = None;
            first = true;
            continue;
        }
        let side = if h > 0. {
            0
        } else if h < 0. {
            1
        } else if let Some(w) = wave {
            w.side
        } else {
            previous = Some(value);
            continue;
        };
        let s = sign(side);
        let (price, level) = (s * close, s * value);
        if wave.is_none_or(|w| w.side != side) {
            if let Some(prior) = wave {
                if !first {
                    refs[prior.side].rotate_right(1);
                    refs[prior.side][0] = Some((prior.price, prior.level));
                }
                first = false;
            }
            wave = Some(Wave {
                side,
                price,
                level,
                count: 0,
                formed: false,
            });
        }
        let w = wave.as_mut().unwrap();
        let new_extreme = price > w.price;
        w.price = max(w.price, price);
        w.level = max(w.level, level);
        w.count += usize::from(h != 0.);
        let was_pending = pending[side].is_some();
        // In strict mode a retest inside the current wave cannot start a
        // candidate. A confirmed wave stays locked until histogram reversal.
        let eligible = if strict {
            !w.formed && new_extreme
        } else {
            !w.formed || previous.is_some_and(|v| level > s * v)
        };
        if w.count >= 2 && eligible {
            for &(ref_price, ref_dif) in refs[side].iter().flatten() {
                if price <= ref_price {
                    break;
                }
                if w.level <= ref_dif && (!strict || w.level < ref_dif) {
                    pending[side] = Some(max(pending[side].unwrap_or(f64::NEG_INFINITY), ref_dif));
                }
            }
        }
        if !was_pending && pending[side].is_some() {
            turns[side] = 0;
            events.push(Event::at(i, side, 0));
            w.formed = false;
        }
        if let Some(prev) = previous {
            for (direction, candidate) in pending.iter_mut().enumerate() {
                let Some(reference) = *candidate else {
                    continue;
                };
                if direction == side && !was_pending {
                    continue;
                }
                let polarity = sign(direction);
                let cleared = polarity * value > reference
                    || (strict && polarity * value == reference);
                // Never backdate a confirmation. A flat DIF or a fresh
                // price extreme interrupts the two-bar reversal.
                let turned = polarity * value < polarity * prev;
                turns[direction] = if turned && !(strict && direction == side && new_extreme) {
                    turns[direction] + 1
                } else {
                    0
                };
                if cleared || turns[direction] >= if strict { 2 } else { 1 } {
                    events.push(Event::at(i, direction, if cleared { 2 } else { 1 }));
                    if direction == side {
                        w.formed = !cleared;
                    }
                    *candidate = None;
                }
            }
        }
        if pending[1 - side].take().is_some() {
            events.push(Event::at(i, 1 - side, 2));
        }
        previous = Some(value);
    }
    events
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use std::cell::RefCell;
    thread_local! {
        static ROWS: RefCell<Vec<[f64;3]>>=const { RefCell::new(Vec::new()) };
        static EVENTS: RefCell<Vec<Event>>=const { RefCell::new(Vec::new()) };
    }
    #[no_mangle]
    pub extern "C" fn macd_event_rows(size: usize) -> *mut f64 {
        ROWS.with_borrow_mut(|rows| {
            rows.resize(size, [0.; 3]);
            rows.as_mut_ptr().cast()
        })
    }
    #[no_mangle]
    pub extern "C" fn macd_events(operation: u32) -> *const u32 {
        ROWS.with_borrow(|rows| {
            EVENTS.with_borrow_mut(|events| {
                *events = match operation {
                    0 => structure(rows),
                    1 => divergences(rows),
                    3 => detect(rows, true),
                    _ => near_cross(rows),
                };
                events.as_ptr().cast()
            })
        })
    }
    #[no_mangle]
    pub extern "C" fn macd_event_count() -> usize {
        EVENTS.with_borrow(Vec::len)
    }
}
