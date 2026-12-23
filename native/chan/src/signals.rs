//! Confirmed pen-level evidence. Event time is the extremum, availability
//! comes from a successor witness. A later wick appends an invalidation
//! timestamp without rewriting the original structural event.
use super::{centers::Center, json, Leg, Row, Value};

#[derive(Default)]
pub(super) struct Momentum {
    fast: f64,
    slow: f64,
    signal: f64,
    pub(super) values: Vec<(f64, f64)>,
}

impl Momentum {
    pub fn push(&mut self, close: f64) {
        if self.values.is_empty() {
            self.fast = close;
            self.slow = close;
        }
        self.fast += 2. / 13. * (close - self.fast);
        self.slow += 2. / 27. * (close - self.slow);
        let dif = self.fast - self.slow;
        self.signal += 0.2 * (dif - self.signal);
        self.values.push((dif, dif - self.signal));
    }

    // Exclude the shared pivot. A zero current area can still indicate
    // weakening on the chart, whereas structural evidence needs both areas.
    pub(super) fn directional_strength(&self, start: usize, end: usize, dir: f64) -> (f64, f64, f64) {
        let mut area = 0.;
        let mut peak = 0_f64;
        let mut dif = f64::NEG_INFINITY;
        for &(v, h) in &self.values[start + 1..=end] {
            area += (h * dir).max(0.);
            peak = peak.max(h * dir);
            dif = dif.max(v * dir);
        }
        (area, peak, dif)
    }

    pub(super) fn strength(&self, p: Leg) -> Option<(f64, f64)> {
        if p.a.bar < 34 {
            return None;
        }
        let dir = if p.b.top { 1. } else { -1. };
        let (area, _, peak) = self.directional_strength(p.a.bar, p.b.bar, dir);
        (area > 0. && area.is_finite() && peak.is_finite()).then_some((area, peak * dir))
    }

    // Auxiliary observations only. A zero return here is a touch
    // or crossing between the two non-overlapping comparison legs.
    fn auxiliary(&self, rows: &[Row], prior: Leg, later: Leg) -> Value {
        let area = |leg: Leg| {
            (leg.a.bar + 1..=leg.b.bar)
                .map(|k| {
                    let mean =
                        |n: usize| rows[k + 1 - n..=k].iter().map(|r| r.4).sum::<f64>() / n as f64;
                    (mean(5) - mean(10)).abs()
                })
                .sum::<f64>()
        };
        let zeros = |value: fn(&(f64, f64)) -> f64| {
            (prior.b.bar + 1..=later.a.bar)
                .find(|&k| {
                    let a = value(&self.values[k - 1]);
                    let b = value(&self.values[k]);
                    b == 0. || (a != 0. && a.is_sign_positive() != b.is_sign_positive())
                })
                .map(|i| rows[i].0)
        };
        json!({"sma5_10_area":area(later),"base_sma5_10_area":area(prior),
          "dif_zero_bar":zeros(|v|v.0),"hist_zero_bar":zeros(|v|v.1),
          "dea_zero_bar":zeros(|v|v.0-v.1)})
    }

    pub fn signals(
        &self,
        rows: &[Row],
        legs: &[Leg],
        centers: &[Center],
    ) -> (Vec<Value>, Vec<Value>) {
        let mut events = Events {
            rows,
            items: vec![],
        };
        let mut divs = vec![];
        for (i, c) in centers.iter().enumerate() {
            if c.exited {
                let retest = legs[c.last + 1];
                let (name, boundary) = if retest.low() > c.hi {
                    ("三买", c.hi)
                } else {
                    ("三卖", c.lo)
                };
                events.record(name, retest, boundary, i, retest.a.bar, None);
            }
            if c.first == 0 {
                continue;
            }
            // Migration must be proved at the comparison endpoint. Do not
            // use the current center's future envelope to classify old moves.
            let entry = legs[c.first - 1];
            let mut high = legs[c.first].a.price;
            let mut low = high;
            for k in c.first..=c.last {
                let leg = legs[k];
                let up = leg.b.top;
                let extreme = if up {
                    leg.a.price <= c.hi && leg.b.price > high.max(c.hi)
                } else {
                    leg.a.price >= c.lo && leg.b.price < low.min(c.lo)
                };
                high = high.max(leg.b.price);
                low = low.min(leg.b.price);
                if k < c.first + 2 || !extreme {
                    continue;
                }
                let trend = i > 0
                    && entry.b.top == up
                    && (if up {
                        low > centers[i - 1].gg
                    } else {
                        high < centers[i - 1].dd
                    });
                let prior = if trend { entry } else { legs[k - 2] };
                let (Some((base, base_dif)), Some((area, dif))) =
                    (self.strength(prior), self.strength(leg))
                else {
                    continue;
                };
                if area >= base
                    || (if up {
                        leg.b.price <= prior.b.price
                    } else {
                        leg.b.price >= prior.b.price
                    })
                {
                    continue;
                }
                divs.push(json!({"level":0,"trend":trend,"side":if up{"top"}else{"bottom"},
                    "from":rows[prior.a.bar].0,"to":rows[prior.b.bar].0,"start":rows[leg.a.bar].0,
                    "time":rows[leg.b.bar].0,"price":leg.b.price,"known_bar":rows[leg.known].0,
                    "auxiliary":self.auxiliary(rows,prior,leg),
                    "area":area,"base":base,"ratio":area/base,"dif":dif,"base_dif":base_dif,"center":i}));
                if !trend {
                    continue;
                }
                let names = if up {
                    ["一卖", "二卖", "类二卖"]
                } else {
                    ["一买", "二买", "类二买"]
                };
                if !events.record(names[0], leg, leg.b.price, i, leg.b.bar, None) {
                    continue;
                }
                let Some(&second) = legs.get(k + 2) else {
                    continue;
                };
                if !events.record(names[1], second, leg.b.price, i, leg.b.bar, Some(leg.b.bar)) {
                    continue;
                }
                let Some(&third) = legs.get(k + 4) else {
                    continue;
                };
                let impulse = if up {
                    legs[k + 3].b.price < legs[k + 1].b.price
                } else {
                    legs[k + 3].b.price > legs[k + 1].b.price
                };
                if impulse {
                    events.record(
                        names[2],
                        third,
                        second.b.price,
                        i,
                        second.b.bar,
                        Some(second.b.bar),
                    );
                }
            }
        }
        events.items.sort_by_key(|v| v["known_bar"].as_i64());
        (events.items, divs)
    }
}

struct Events<'a> {
    rows: &'a [Row],
    items: Vec<Value>,
}
impl Events<'_> {
    fn record(
        &mut self,
        kind: &str,
        p: Leg,
        boundary: f64,
        center: usize,
        guard: usize,
        parent: Option<usize>,
    ) -> bool {
        let r = self.rows;
        let buy = kind.ends_with('买');
        let invalid = r[guard + 1..]
            .iter()
            .find(|row| {
                if buy {
                    row.3 <= boundary
                } else {
                    row.2 >= boundary
                }
            })
            .map(|row| row.0);
        // A setup already broken by the time it became observable was
        // never a confirmed signal. Never backfill it into a replay.
        if invalid.is_some_and(|t| t <= r[p.known].0) {
            return false;
        }
        self.items.push(
            json!({"kind":kind,"time":r[p.b.bar].0,"price":p.b.price,"level":0,
            "known_bar":r[p.known].0,"first_seen_at":r[p.known].0,"fractal_first_seen_at":r[p.b.observed].0,
            "state":if invalid.is_some(){"invalid"}else{"confirmed"},
            "invalidated_at":invalid,"invalidation":boundary,"center":center,
            "parent_time":parent.map(|i|r[i].0)}),
        );
        true
    }
}
