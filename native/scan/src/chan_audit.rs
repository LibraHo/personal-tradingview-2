//! Causal cross-check for the chart's adaptive path. Indices in this module
//! refer to the original bars, not the displayed (possibly clipped) strokes.
use super::{Anchor, Row};
use pyo3::PyResult;
use serde_json::{json, Value};

#[derive(Clone, Copy)]
struct Pivot {
    bar: usize,
    price: f64,
    top: bool,
    block: usize,
}

#[derive(Clone, Copy)]
struct Leg {
    a: Pivot,
    b: Pivot,
    known: usize,
}

impl Leg {
    fn low(self) -> f64 {
        self.a.price.min(self.b.price)
    }
    fn high(self) -> f64 {
        self.a.price.max(self.b.price)
    }
}

// Confirm the right neighbour only after a new, non-containing block.
// A more extreme endpoint can replace only the uncommitted last pivot.
fn locked(rows: &[Row]) -> PyResult<Vec<Leg>> {
    let ranges: Vec<_> = rows.iter().map(|r| (r.2, r.3)).collect();
    let blocks = crate::analysis_strokes::audit_blocks(&ranges)?;
    let mut pivots: Vec<Pivot> = Vec::new();
    let mut legs = Vec::new();
    for (i, w) in blocks.windows(4).enumerate() {
        let [a, b, c, next] = w else { continue };
        let high = |v: &(usize, usize, usize)| rows[v.1].2;
        let low = |v: &(usize, usize, usize)| rows[v.2].3;
        let top = high(b) > high(a).max(high(c)) && low(b) > low(a).max(low(c));
        if !top && !(high(b) < high(a).min(high(c)) && low(b) < low(a).min(low(c))) {
            continue;
        }
        let p = Pivot {
            bar: if top { b.1 } else { b.2 },
            price: if top { high(b) } else { low(b) },
            top,
            block: i + 1,
        };
        let Some(last) = pivots.last_mut() else {
            pivots.push(p);
            continue;
        };
        let stronger = if top {
            p.price > last.price
        } else {
            p.price < last.price
        };
        if last.top == top {
            if stronger {
                *last = p;
            }
            continue;
        }
        if !stronger || p.block - last.block < 3 || p.bar - last.bar < 4 {
            continue;
        }
        let n = pivots.len();
        if n >= 2 {
            legs.push(Leg {
                a: pivots[n - 2],
                b: pivots[n - 1],
                known: next.0,
            });
        }
        pivots.push(p);
    }
    Ok(legs)
}

fn position(price: f64, low: f64, high: f64) -> &'static str {
    if price > high {
        "above"
    } else if price < low {
        "below"
    } else {
        "inside"
    }
}

fn centers(rows: &[Row], legs: &[Leg]) -> Vec<Value> {
    let mut result = Vec::new();
    let mut i = 0;
    while i + 3 <= legs.len() {
        let seed = &legs[i..i + 3];
        let lo = seed
            .iter()
            .map(|p| p.low())
            .fold(f64::NEG_INFINITY, f64::max);
        let hi = seed.iter().map(|p| p.high()).fold(f64::INFINITY, f64::min);
        if lo >= hi {
            i += 1;
            continue;
        }
        let mut end = i + 2;
        let mut exit = None;
        let mut departure = 0;
        // The first three legs set the core. A departure needs a separate,
        // locked retest wholly outside the core, including neither boundary.
        while end + 1 < legs.len() {
            let p = legs[end + 1];
            if (departure == 1 && p.low() > hi) || (departure == -1 && p.high() < lo) {
                exit = Some(json!({"side":if p.low()>hi {"above"} else {"below"},
                    "retest_bar":rows[p.b.bar].0,"known_bar":rows[p.known].0}));
                break;
            }
            departure = if p.b.top && p.b.price > hi {
                1
            } else if !p.b.top && p.b.price < lo {
                -1
            } else {
                0
            };
            end += 1;
        }
        result.push(json!({"low":lo,"high":hi,"first_leg":i,"last_leg":end,
            "origin_time":rows[legs[i].a.bar].0,"formed_bar":rows[legs[i+2].b.bar].0,
            "known_bar":rows[legs[i+2].known].0,"exit":exit}));
        i = end + 1;
    }
    result
}

pub(super) fn audit(rows: &[Row], anchors: &[Anchor], report: &Value) -> PyResult<Value> {
    if rows.is_empty() {
        return Ok(Value::Null);
    }
    let legs = locked(rows)?;
    let zones = centers(rows, &legs);
    let time = |i: usize| rows[i].0;
    let pens: Vec<_> = legs
        .iter()
        .map(|p| {
            json!({"from":time(p.a.bar),"to":time(p.b.bar),
        "p0":p.a.price,"p1":p.b.price,"known_bar":time(p.known),"lag_bars":p.known-p.b.bar})
        })
        .collect();
    let offset = anchors.len() - report["strokes"].as_array().map_or(0, Vec::len);
    let mut detail = Vec::new();
    for (index, z) in report["platforms"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let start = z["start"].as_u64().unwrap() as usize;
        let end = z["end"].as_u64().unwrap() as usize;
        let mut lines = Vec::new();
        for k in start..end {
            let (x, y) = (anchors[k + offset].0, anchors[k + offset + 1].0);
            let found = legs.iter().find(|p| p.a.bar == x && p.b.bar == y);
            lines.push(json!({"from_index":k,"to_index":k+1,
                "role":if z["clipped"]==true {"clipped"} else if k<start+3 {"core"} else {"extension"},
                "matched_known_bar":found.map(|p|time(p.known))}));
        }
        let (lo, hi) = (z["low"].as_f64().unwrap(), z["high"].as_f64().unwrap());
        let matched = zones.iter().position(|c| {
            c["origin_time"] == z["origin_time"] && c["low"] == z["low"] && c["high"] == z["high"]
        });
        detail.push(
            json!({"platform":index,"legs":lines,"matched_center":matched,
            "close_position":position(rows.last().unwrap().4,lo,hi)}),
        );
    }
    Ok(json!({"profile":"locked-new-pen-v1","pens":pens,"centers":zones,"chart_centers":detail}))
}
