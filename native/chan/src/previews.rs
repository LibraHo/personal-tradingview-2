//! Chart-only, provisional observations. Never fed into watch_events or orders.
use super::{centers::Center, json, Leg, Pivot, Session, Value};

impl Session {
    fn weakening(&self, leg: Leg, base: Leg, trend: bool) -> Option<(usize, Value)> {
        let rows = &self.rows;
        let ((area, dif), (old, old_dif)) =
            (self.momentum.strength(leg)?, self.momentum.strength(base)?);

        let dir = if leg.b.top { 1. } else { -1. };
        let peak = |p: Leg| {
            self.momentum.values[p.a.bar + 1..=p.b.bar]
                .iter()
                .map(|v| v.1 * dir)
                .fold(0., f64::max)
        };
        let (h, h0) = (peak(leg), peak(base));
        let votes =
            usize::from(area < old) + usize::from(h < h0) + usize::from(dif * dir < old_dif * dir);
        if votes == 0 {
            return None;
        }
        let metrics = json!({"area_ratio":area/old,"peak_ratio":h/h0,"dif":dif,"base_dif":old_dif,"votes":votes,
                "from":rows[base.a.bar].0,"to":rows[base.b.bar].0,"start":rows[leg.a.bar].0,"trend":trend});
        Some((votes, metrics))
    }

    // Chart-only alternative when consecutive cores migrate but their outer
    // ranges overlap. The prior same-direction push is already locked.
    pub(super) fn swing_candidates(&self, zones: &[Center], confirmed: &[Value]) -> Vec<Value> {
        let rows = &self.rows;
        let legs = &self.pens.legs;
        let mut out = Vec::new();
        for pair in zones.windows(2) {
            let (old, c) = (&pair[0], &pair[1]);
            let up = c.lo > old.hi;
            if !up && c.hi >= old.lo {
                continue;
            }
            let origin = legs[c.first].a.price;
            let mut limit = if up {
                c.hi.max(origin)
            } else {
                c.lo.min(origin)
            };
            for k in c.first..=c.last {
                let leg = legs[k];
                if leg.b.top != up {
                    continue;
                }
                let new_extreme = if up {
                    leg.b.price > limit
                } else {
                    leg.b.price < limit
                };
                if !new_extreme {
                    continue;
                }
                limit = leg.b.price;
                if k < c.first + 2
                    || (if up {
                        leg.a.price > c.hi
                    } else {
                        leg.a.price < c.lo
                    })
                {
                    continue;
                }
                let first = if up { "一卖" } else { "一买" };
                if confirmed
                    .iter()
                    .any(|e| e["kind"] == first && e["time"] == rows[leg.b.bar].0)
                {
                    continue;
                }
                let Some((votes, metrics)) = self.weakening(leg, legs[k - 2], false) else {
                    continue;
                };
                let breach = rows[leg.b.bar + 1..]
                    .iter()
                    .find(|r| if up { r.2 >= limit } else { r.3 <= limit })
                    .map(|r| r.0);
                for offset in [0, 2] {
                    let Some(p) = legs.get(k + offset) else {
                        continue;
                    };
                    if breach.is_some_and(|t| t <= rows[p.known].0) {
                        continue;
                    }
                    let kind = if offset == 0 {
                        first
                    } else if up {
                        "二卖"
                    } else {
                        "二买"
                    };
                    out.push(json!({"time":rows[p.b.bar].0,"price":p.b.price,"kind":kind,
                      "observed_at":rows[p.known].0,"parent_time":rows[leg.b.bar].0,
                      "invalid_at":breach,"boundary":limit,"metrics":metrics,
                      "sensitivity":if votes>=2 {"balanced"}else{"early"}}));
                }
            }
        }
        out.sort_by_key(|p| p["observed_at"].as_i64());
        out
    }

    pub(super) fn previews(&self, zones: &[Center], confirmed: &[Value]) -> Vec<Value> {
        let mut out = Vec::new();
        let rows = &self.rows;
        let legs = &self.pens.legs;
        let (Some(last), Some(&tail), Some(c)) =
            (legs.last(), self.pens.pivots.last(), zones.last())
        else {
            return out;
        };
        let end = rows.len() - 1;
        let pending = Leg {
            a: last.b,
            b: tail,
            known: tail.observed,
        };
        // A closed bar may extend the provisional endpoint or begin its return.
        let extreme = |a: Pivot, top: bool| -> Option<Pivot> {
            let mut best = a.bar + 1;
            if best > end {
                return None;
            }
            let price = |i: usize| if top { rows[i].2 } else { rows[i].3 };
            for i in best + 1..=end {
                if if top {
                    price(i) > price(best)
                } else {
                    price(i) < price(best)
                } {
                    best = i
                }
            }
            Some(Pivot {
                bar: best,
                price: price(best),
                top,
                block: a.block,
                observed: end,
            })
        };
        let mut paths = vec![];
        if let Some(q) = extreme(tail, tail.top).filter(|p| {
            if tail.top {
                p.price >= tail.price
            } else {
                p.price <= tail.price
            }
        }) {
            paths.push((last.b, q, *last, false));
        } else {
            paths.push((last.b, tail, *last, true));
            if let Some(q) = extreme(tail, !tail.top).filter(|p| {
                p.bar >= tail.bar + 2
                    && if p.top {
                        p.price > tail.price
                    } else {
                        p.price < tail.price
                    }
            }) {
                paths.push((tail, q, pending, false));
            }
        }
        for (a, b, prior, formed) in paths {
            let up = b.top;
            if b.bar <= a.bar
                || (if up {
                    b.price <= a.price
                } else {
                    b.price >= a.price
                })
            {
                continue;
            }
            let k = legs.len() + usize::from(a.bar == tail.bar);
            let mut emit =
                |kind: &str, boundary: f64, reason: &str, metrics: Value, balanced: bool| {
                    out.push(
                        json!({"kind":kind,"time":rows[b.bar].0,"price":b.price,"as_of":rows[end].0,
                    "fractal_at":formed.then_some(rows[b.observed].0),"state":"pending",
                    "sensitivity":if formed && balanced {"balanced"}else{"early"},
                    "boundary":boundary,"reason":reason,"metrics":metrics}),
                    );
                };
            let clear = |start: usize, limit: f64| {
                rows[start + 1..]
                    .iter()
                    .all(|r| if up { r.2 < limit } else { r.3 > limit })
            };
            if !c.exited && k > c.first + 3 && c.last == legs.len() - 1 {
                let edge = if up { c.lo } else { c.hi };
                // The first pullback after departure must stay outside, wicks included.
                if (if up {
                    a.price < edge && prior.a.price >= edge
                } else {
                    a.price > edge && prior.a.price <= edge
                }) && clear(a.bar, edge)
                {
                    emit(
                        if up { "三卖" } else { "三买" },
                        edge,
                        "首次回试仍在中枢外",
                        Value::Null,
                        true,
                    );
                }
            }
            let prev = legs[k - 2];
            if confirmed.iter().any(|e| {
                e["kind"] == if up { "一卖" } else { "一买" }
                    && e["state"] == "confirmed"
                    && e["time"] == rows[prev.b.bar].0
            }) && clear(prev.b.bar, prev.b.price)
            {
                emit(
                    if up { "二卖" } else { "二买" },
                    prev.b.price,
                    "一类点后的首次回试未破前极值",
                    Value::Null,
                    true,
                );
            }
            if c.exited || k < c.first + 2 {
                continue;
            }
            let trend = zones.len() > 1 && c.first > 0 && legs[c.first - 1].b.top == up && {
                let z = &zones[zones.len() - 2];
                if up {
                    c.dd.min(a.price) > z.gg
                } else {
                    c.gg.max(a.price) < z.dd
                }
            };
            let base = if trend { legs[c.first - 1] } else { prev };
            let limit = if up {
                base.b.price.max(c.hi)
            } else {
                base.b.price.min(c.lo)
            };
            if !(if up {
                b.price > limit && a.price <= c.hi
            } else {
                b.price < limit && a.price >= c.lo
            }) {
                continue;
            }
            let leg = Leg { a, b, known: end };
            let Some((votes, metrics)) = self.weakening(leg, base, trend) else {
                continue;
            };
            let reason = if trend {
                "趋势背驰观察"
            } else {
                "盘整背驰观察"
            };
            emit(
                if up { "顶背" } else { "底背" },
                limit,
                reason,
                metrics.clone(),
                votes >= 2,
            );
            if trend && (if up { b.price > c.gg } else { b.price < c.dd }) {
                emit(
                    if up { "一卖" } else { "一买" },
                    b.price,
                    reason,
                    metrics,
                    votes >= 2,
                );
            }
        }
        out
    }
}
