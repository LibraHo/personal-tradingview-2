//! Confirm only from completed child legs. A gap requires an opposite
//! feature fractal. A stronger extreme cancels a pending gap.
use super::{json, Leg, Row, Value};
use crate::centers::overlap;

#[derive(Clone, Copy)]
struct Feature {
    index: usize,
    hi: f64,
    lo: f64,
}
#[derive(Default)]
struct Features(Vec<Feature>);

impl Features {
    fn push(&mut self, legs: &[Leg], i: usize, dir: f64) -> Option<(usize, bool)> {
        let v = Feature {
            index: i,
            hi: legs[i].a.price * dir,
            lo: legs[i].b.price * dir,
        };
        let n = self.0.len();
        if let Some(a) = self.0.last().copied() {
            if (a.hi >= v.hi && a.lo <= v.lo) || (a.hi <= v.hi && a.lo >= v.lo) {
                let up = n < 2 || a.hi > self.0[n - 2].hi;
                let replace = if up { v.hi > a.hi } else { v.hi < a.hi };
                self.0[n - 1] = Feature {
                    index: if replace { i } else { a.index },
                    hi: if up { a.hi.max(v.hi) } else { a.hi.min(v.hi) },
                    lo: if up { a.lo.max(v.lo) } else { a.lo.min(v.lo) },
                };
                return None;
            }
        }
        self.0.push(v);
        if n < 2 {
            return None;
        }
        let (l, m) = (self.0[n - 2], self.0[n - 1]);
        (m.hi > l.hi.max(v.hi) && m.lo > l.lo.max(v.lo)).then_some((m.index, l.hi < m.lo))
    }
}

struct Proof {
    pivot: usize,
    feature: usize,
    witness: usize,
    reason: &'static str,
}

fn turn(legs: &[Leg], start: usize) -> Option<Proof> {
    let dir = if legs[start].b.top { 1.0 } else { -1.0 };
    let mut seq = Features::default();
    let mut pending: Option<Proof> = None;
    let mut first_break: Option<usize> = None;
    let mut reverse = Features::default();
    let mut best = start;
    for i in start + 1..legs.len() {
        if legs[i].b.price * dir > legs[best].b.price * dir {
            best = i;
            pending = None;
            first_break = None;
        }
        if (i - start) % 2 == 0 {
            if let Some(proof) = &pending {
                if reverse.push(legs, i, -dir).is_some() {
                    return Some(Proof {
                        witness: i,
                        ..*proof
                    });
                }
            }
            continue;
        }
        // Lesson 71: a reversal strictly engulfing the last standardized
        // feature straddles the possible boundary. Save it BEFORE inclusion
        // can hide the turn. Keep the continuous sequence as a fallback
        // if the original trend resumes and cancels the candidate.
        if i >= start + 3 && i == best + 1 && pending.is_none() {
            let first = legs[i];
            if seq
                .0
                .last()
                .is_some_and(|left| first.a.price * dir > left.hi && first.b.price * dir < left.lo)
            {
                first_break = Some(i);
            }
        }
        let feature = seq.push(legs, i, dir);
        if let Some(pivot) = first_break {
            if i >= pivot + 2
                && legs[i].b.price * dir < legs[pivot].b.price * dir
                && overlap(&legs[pivot..pivot + 3]).is_some()
            {
                return Some(Proof {
                    pivot,
                    feature: i,
                    witness: i,
                    reason: "first_reversal_break",
                });
            }
            continue;
        }
        let Some((pivot, gap)) = feature else {
            continue;
        };
        if pivot < start + 3 || pivot != best + 1 || pending.is_some() {
            continue;
        }
        let proof = Proof {
            pivot,
            feature: i,
            witness: i,
            reason: if gap {
                "gap_reverse_fractal"
            } else {
                "feature_fractal"
            },
        };
        if !gap {
            return Some(proof);
        }
        // A contained run can have consumed several opposite features
        // before the primary sequence is first observable.
        reverse = Features::default();
        for j in (pivot + 1..i).step_by(2) {
            if reverse.push(legs, j, -dir).is_some() {
                return Some(proof);
            }
        }
        pending = Some(proof);
    }
    None
}

// Partition connected runs only. Never infer a segment across a skipped
// invalid seed, even when recursing into already completed segments.
pub(super) fn build(rows: &[Row], legs: &[Leg]) -> (Vec<Leg>, Vec<Value>) {
    let (mut output, mut detail) = (vec![], vec![]);
    let mut start = 0;
    let mut known = 0;
    while start < legs.len() {
        let mut end = start + 1;
        while end < legs.len() && legs[end - 1].b.bar == legs[end].a.bar {
            end += 1
        }
        // Only the exact endpoint of a confirmed segment can wait through
        // a consolidation. Never extend across a gap or a rejected seed.
        let mut anchored = false;
        while start + 3 <= end {
            let seed = &legs[start..start + 3];
            let dir = if seed[0].b.top { 1.0 } else { -1.0 };
            if overlap(seed).is_none()
                || dir * (seed[1].b.price - seed[0].a.price) < 0.
            {
                anchored = false;
                start += 1;
                continue;
            }
            if dir * (seed[2].b.price - seed[0].b.price) < 0. {
                if !anchored {
                    start += 1;
                    continue;
                }
                // The third leg stalled inside the first. Wait for a strict
                // breakout in either direction before choosing a new seed.
                let Some(exit) = legs[start + 3..end].iter().find(|leg| {
                    dir * (leg.b.price - seed[0].a.price) < 0.
                        || dir * (leg.b.price - seed[0].b.price) > 0.
                }) else {
                    break;
                };
                known = known.max(exit.known);
                if dir * (exit.b.price - seed[0].a.price) < 0. {
                    anchored = false;
                    start += 1;
                    continue;
                }
            }
            let Some(proof) = turn(&legs[..end], start) else {
                break;
            };
            known = known.max(legs[proof.witness].known);
            let segment = Leg {
                a: legs[start].a,
                b: legs[proof.pivot].a,
                known,
            };
            let mut item = segment.json(rows);
            item["first_leg"] = json!(start);
            item["last_leg"] = json!(proof.pivot - 1);
            item["witness_leg"] = json!(proof.witness);
            item["feature_known_bar"] = json!(rows[legs[proof.feature].known].0);
            item["reason"] = json!(proof.reason);
            output.push(segment);
            detail.push(item);
            start = proof.pivot;
            anchored = true;
        }
        start = end;
    }
    (output, detail)
}
