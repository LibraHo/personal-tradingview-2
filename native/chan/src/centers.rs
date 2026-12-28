//! A positive-width core is fixed by three adjacent confirmed legs.
//! Departure is not an exit until a separate locked retracement stays outside.
use super::{json, Leg, Row, Value};

/// Historical context only. The incoming move must span the whole core.
/// Never extrapolate across a price gap or borrow a second incoming leg.
pub fn entry_touch(rows: &[Row], from: (usize, f64), to: (usize, f64), lo: f64, hi: f64) -> Option<i64> {
    if !(lo < hi && ((from.1 < lo && to.1 >= hi) || (from.1 > hi && to.1 <= lo))) {
        return None;
    }
    rows.get(from.0..to.0)?.iter().find(|r| r.2 >= lo && r.3 <= hi).map(|r| r.0)
}

pub(super) fn overlap(seed: &[Leg]) -> Option<(f64, f64)> {
    let low = seed
        .iter()
        .map(|p| p.low())
        .fold(f64::NEG_INFINITY, f64::max);
    let high = seed.iter().map(|p| p.high()).fold(f64::INFINITY, f64::min);
    (low < high).then_some((low, high))
}

pub(super) struct Center {
    pub first: usize,
    pub last: usize,
    pub lo: f64,
    pub hi: f64,
    pub exited: bool,
    pub dd: f64,
    pub gg: f64,
}

pub(super) fn find(legs: &[Leg]) -> Vec<Center> {
    let mut result = Vec::new();
    let mut start = 0;
    while start < legs.len() {
        let mut end = start + 1;
        while end < legs.len() && legs[end - 1].b.bar == legs[end].a.bar {
            end += 1
        }
        while start + 3 <= end {
            let Some((lo, hi)) = overlap(&legs[start..start + 3]) else {
                start += 1;
                continue;
            };
            let mut last = start + 2;
            let mut exited = false;
            while last + 1 < end {
                let (d, p) = (legs[last], legs[last + 1]);
                if last > start + 2 && ((d.b.top && p.low() > hi) || (!d.b.top && p.high() < lo)) {
                    exited = true;
                    break;
                }
                last += 1;
            }
            // The departure endpoint is shared with the following formation.
            let core = &legs[start..=last - usize::from(exited)];
            result.push(Center {
                first: start,
                last,
                lo,
                hi,
                exited,
                dd: core.iter().map(|l| l.low()).fold(f64::INFINITY, f64::min),
                gg: core
                    .iter()
                    .map(|l| l.high())
                    .fold(f64::NEG_INFINITY, f64::max),
            });
            start = last + 1;
        }
        start = end;
    }
    result
}

pub(super) fn describe(r: &[Row], legs: &[Leg], centers: &[Center]) -> Vec<Value> {
    centers
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let exit = c.exited.then(|| {
                let p = legs[c.last + 1];
                json!({"side":if p.low()>c.hi {"above"}else{"below"},
                "retest_bar":r[p.b.bar].0,"known_bar":r[p.known].0})
            });
            // Preserve each observed envelope. Removing the departure
            // endpoint from the final oscillation is knowable only when
            // the next, entirely external, retracement is locked.
            let seed = &legs[c.first..c.first+3];
            let seed_dd=seed.iter().map(|l|l.low()).fold(f64::INFINITY,f64::min);
            let seed_gg=seed.iter().map(|l|l.high()).fold(f64::NEG_INFINITY,f64::max);
            let (mut dd,mut gg)=(seed_dd,seed_gg);
            let mut updates=vec![];
            for leg in &legs[c.first+3..c.last+1] {
                dd=dd.min(leg.low());
                gg=gg.max(leg.high());
                updates.push(json!({"known_bar":r[leg.known].0,"dd":dd,"gg":gg,"last_bar":r[leg.b.bar].0,"state":"observed"}));
            }
            if c.exited {
                updates.push(json!({"known_bar":r[legs[c.last+1].known].0,"dd":c.dd,"gg":c.gg,
                    "last_bar":r[legs[c.last].b.bar].0,"state":"exited"}));
            }
            let relation = if i == 0 {
                "first"
            } else {
                let prev = &centers[i - 1];
                if !prev.exited
                    || legs[prev.last].b.bar != legs[prev.last + 1].a.bar
                    || legs[prev.last + 1..=c.first]
                        .windows(2)
                        .any(|w| w[0].b.bar != w[1].a.bar)
                {
                    "first"
                } else if c.hi >= prev.lo && c.lo <= prev.hi {
                    "overlapping"
                } else if c.dd > prev.gg {
                    "higher"
                } else if c.gg < prev.dd {
                    "lower"
                } else {
                    "expansion"
                }
            };
            let entry = c.first.checked_sub(1).and_then(|i| {
                let p = legs[i];
                if p.b.bar != legs[c.first].a.bar { return None; }
                entry_touch(r, (p.a.bar, p.a.price), (p.b.bar, p.b.price), c.lo, c.hi)
            });
            json!({"entry_start":entry,"low":c.lo,"high":c.hi,"first_leg":c.first,"last_leg":c.last,
            "origin_time":r[legs[c.first].a.bar].0,"formed_bar":r[legs[c.first+2].b.bar].0,
            "known_bar":r[legs[c.first+2].known].0,"exit":exit,
            "last_bar":r[legs[c.last].b.bar].0,"dd":c.dd,"gg":c.gg,
            "seed_dd":seed_dd,"seed_gg":seed_gg,"updates":updates,
            "range_known_bar":r[legs[c.last+usize::from(c.exited)].known].0,
            "relation":relation,"nine_leg_watch":c.last+1-c.first-usize::from(c.exited)>=9})
        })
        .collect()
}
