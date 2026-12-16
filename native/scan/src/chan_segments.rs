//! Stroke-level segments. Work in signed price space so falling segments
//! use the same feature-sequence and gap tests as rising ones.
use serde_json::{json, Value};

#[derive(Clone, Copy)]
struct Feature {
    index: usize,
    lo: f64,
    hi: f64,
}

// A feature is a counter-directional stroke. Return the pivot, whether
// the left pair has a gap, and the first endpoint proving the fractal.
fn turns(p: &[f64], start: usize, dir: f64) -> Vec<(usize, bool, usize)> {
    let mut seq: Vec<Feature> = Vec::new();
    let mut found = Vec::new();
    for i in (start + 1..p.len().saturating_sub(1)).step_by(2) {
        let f = Feature {
            index: i,
            hi: dir * p[i],
            lo: dir * p[i + 1],
        };
        let n = seq.len();
        if n > 0 {
            let a = seq[n - 1];
            if (a.hi >= f.hi && a.lo <= f.lo) || (a.hi <= f.hi && a.lo >= f.lo) {
                let up = n < 2 || a.hi > seq[n - 2].hi;
                seq[n - 1] = Feature {
                    index: if (up && f.hi > a.hi) || (!up && f.hi < a.hi) {
                        i
                    } else {
                        a.index
                    },
                    hi: if up { a.hi.max(f.hi) } else { a.hi.min(f.hi) },
                    lo: if up { a.lo.max(f.lo) } else { a.lo.min(f.lo) },
                };
                continue;
            }
        }
        seq.push(f);
        if n >= 2 {
            let (left, mid) = (seq[n - 2], seq[n - 1]);
            if mid.hi > left.hi.max(f.hi) && mid.lo > left.lo.max(f.lo) {
                found.push((mid.index, left.hi < mid.lo, i + 1));
            }
        }
    }
    found
}

pub fn segments(p: &[f64], offset: usize) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut start = 0;
    while start + 3 < p.len() {
        let dir = if p[start + 1] > p[start] { 1. } else { -1. };
        let val = |i: usize| dir * p[i];
        if val(start).max(val(start + 2)) >= val(start + 1).min(val(start + 3))
            || val(start + 2) < val(start)
            || val(start + 3) < val(start + 1)
        {
            // A one-stroke reversal can cross the origin, then immediately
            // be exceeded itself. Never bridge it with a made-up segment.
            // Resume from the next valid triple, keeping the newest connected run.
            start += 1;
            continue;
        }
        let peaks = turns(p, start, dir);
        let mut best = start + 3;
        let mut done = None;
        let mut reason = "forming";
        for i in start + 3..p.len() {
            if val(i) > val(best) {
                best = i;
                reason = "forming";
            }
            if val(i) <= val(start) {
                done = Some(i);
                reason = "origin";
                break;
            }
            if let Some(&(_, gap, _)) = peaks
                .iter()
                .find(|&&(pivot, _, seen)| pivot == best && seen <= i)
            {
                if !gap {
                    done = Some(i);
                    reason = "fractal";
                    break;
                }
                reason = "gap_wait";
                if turns(&p[..=i], best, -dir)
                    .iter()
                    .any(|&(k, _, _)| k >= best + 3)
                {
                    done = Some(i);
                    reason = "gap";
                    break;
                }
            }
        }
        if best >= offset && start >= offset {
            if out.last().is_some_and(|last| last["end"] != start-offset) {
                out.clear();
            }
            out.push(json!({"start":start-offset,"end":best-offset,
                "confirmed":done.map(|k|k-offset),"reason":reason,"up":dir>0.}));
        }
        if done.is_none() {
            break;
        }
        start = best;
    }
    out
}
