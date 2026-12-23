//! Directional inclusion and first-observation clocks for locked-new-pen-v2.
use super::{json, Leg, Pivot, Row, Value};

#[derive(Clone, Copy)]
struct Block {
    start: usize,
    hi: usize,
    lo: usize,
    dir: i8,
}

#[derive(Default)]
pub(super) struct Pens {
    blocks: Vec<Block>,
    pub(super) pivots: Vec<Pivot>,
    fractals: Vec<(Pivot, usize, &'static str)>,
    pub legs: Vec<Leg>,
}

fn stronger(p: Pivot, prior: Pivot) -> bool {
    if p.top {
        p.price > prior.price
    } else {
        p.price < prior.price
    }
}

impl Pens {
    // All stored indices refer to the unchanged raw prefix. Only the last
    // inclusion block and the unfinished endpoint may be rewritten.
    pub fn push(&mut self, r: &[Row]) {
        let i = r.len() - 1;
        let mut dir = 0;
        if let Some(b) = self.blocks.last_mut() {
            let (h, l) = (r[i].2, r[i].3);
            let (ph, pl) = (r[b.hi].2, r[b.lo].3);
            if h > ph && l > pl {
                dir = 1
            } else if h < ph && l < pl {
                dir = -1
            } else {
                // Initial chain keeps its envelope. Equal prices retain
                // the first original position for both extreme timestamps.
                if if b.dir < 0 { h < ph } else { h > ph } {
                    b.hi = i;
                }
                if if b.dir > 0 { l > pl } else { l < pl } {
                    b.lo = i;
                }
                return;
            }
        }
        self.blocks.push(Block {
            start: i,
            hi: i,
            lo: i,
            dir,
        });
        // Inclusion into a rising right group only raises its bounds;
        // into a falling one it only lowers them. V2 can therefore use
        // the first closed candle of that group as the fractal witness.
        let n = self.blocks.len();
        if n < 3 {
            return;
        }
        let [a, b, c] = self.blocks[n - 3..n] else {
            unreachable!()
        };
        let top = r[b.hi].2 > r[a.hi].2.max(r[c.hi].2) && r[b.lo].3 > r[a.lo].3.max(r[c.lo].3);
        if !top && !(r[b.hi].2 < r[a.hi].2.min(r[c.hi].2) && r[b.lo].3 < r[a.lo].3.min(r[c.lo].3)) {
            return;
        }
        let bar = if top { b.hi } else { b.lo };
        let p = Pivot {
            bar,
            price: if top { r[bar].2 } else { r[bar].3 },
            top,
            block: n - 2,
            observed: c.start,
        };
        let role = self.accept(p, i, r);
        self.fractals.push((p, i, role));
    }

    // Strict order concerns both bounds of the two center groups,
    // including the case where a pending endpoint is being extended.
    fn ordered(&self, a: Pivot, b: Pivot, r: &[Row]) -> bool {
        let (top, bottom) = if a.top { (a, b) } else { (b, a) };
        let (hi, lo) = (self.blocks[top.block], self.blocks[bottom.block]);
        r[hi.hi].2 > r[lo.hi].2 && r[hi.lo].3 > r[lo.lo].3
    }

    fn accept(&mut self, p: Pivot, known: usize, r: &[Row]) -> &'static str {
        let n = self.pivots.len();
        let Some(&last) = self.pivots.last() else {
            self.pivots.push(p);
            return "initial";
        };
        let extends = last.top == p.top && stronger(p, last);
        // Only the unconfirmed initial pair can change origin. Reconsider
        // local fractals seen so far without rewriting their role history.
        if n == 1 || (n == 2 && extends) {
            let start = self.pivots[0];
            let mut best = None;
            for &(q, _, _) in &self.fractals {
                if q.top == p.top
                    || p.block - q.block < 3
                    || p.bar - q.bar < 4
                    || (n == 2 && (q.block <= start.block || !stronger(q, start)))
                    || !self.ordered(q, p, r)
                {
                    continue;
                }
                if best.is_none_or(|old| stronger(q, old)) {
                    best = Some(q);
                }
            }
            if let Some(q) = best {
                self.pivots.clear();
                self.pivots.extend([q, p]);
                return if q.block == start.block {
                    "opposite"
                } else {
                    "reanchor"
                };
            }
        }
        if last.top == p.top {
            if !extends {
                return "weaker";
            }
            if n >= 2 && !self.ordered(self.pivots[n - 2], p, r) {
                return "unordered";
            }
            self.pivots[n - 1] = p;
            return "extend";
        }
        if !self.ordered(last, p, r) {
            return "unordered";
        }
        if p.block - last.block < 3 || p.bar - last.bar < 4 {
            return "spacing";
        }
        if n >= 2 {
            self.legs.push(Leg {
                a: self.pivots[n - 2],
                b: self.pivots[n - 1],
                known,
            });
        }
        self.pivots.push(p);
        "opposite"
    }

    pub fn evidence(&self, rows: &[Row], include_blocks: bool) -> Value {
        let t = |i: usize| rows[i].0;
        let pens: Vec<_> = self
            .legs
            .iter()
            .map(|p| {
                let outside = rows[p.a.bar..=p.b.bar]
                    .iter()
                    .find(|r| r.2 > p.high() || r.3 < p.low());
                let mut v = p.json(rows);
                v["merged_gap"] = json!(p.b.block - p.a.block);
                v["raw_gap"] = json!(p.b.bar - p.a.bar);
                v["outside_bar"] = json!(outside.map(|r| r.0));
                v
            })
            .collect();
        let tail = self
            .pivots
            .last()
            .map(|p| json!({"time":t(p.bar),"top":p.top,"price":p.price,"state":"pending"}));
        let mut result = json!({"profile":super::PROFILE,"tail":tail});
        result["pens"] = Value::Array(pens);
        if include_blocks {
            let blocks: Vec<_> = self
                .blocks
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    let next = self.blocks.get(i + 1);
                    json!({"from":t(b.start),"to":t(next.map_or(rows.len(),|x|x.start)-1),
                   "high_at":t(b.hi),"low_at":t(b.lo),"direction":b.dir,
                   "known_bar":next.map(|x|t(x.start))})
                })
                .collect();
            result["blocks"] = Value::Array(blocks);
        }
        result["fractals"] = Value::Array(
            self.fractals
                .iter()
                .map(|(p, known, role)| {
                    json!({"time":t(p.bar),"price":p.price,"top":p.top,"block":p.block,
                "first_seen_at":t(p.observed),"known_bar":t(*known),"role":role})
                })
                .collect(),
        );
        result
    }
}
