// Diagnostics frozen at lock time. Never use the final envelope of a center.
use super::{centers::Center, json, Session, Value};
impl Session {
    pub(super) fn annotate(&self, out: &mut Value, zones: &[Center]) {
        let legs = &self.pens.legs;
        let rows = &self.rows;
        for (i, p) in legs.iter().enumerate() {
            let dir = if p.b.top { 1. } else { -1. };
            let strength = |j: usize| {
                self.momentum
                    .directional_strength(legs[j].a.bar, legs[j].b.bar, dir)
            };
            let (area, peak, dif) = strength(i);
            let mut f = json!({"area":area,"peak":peak,"dif":dif*dir,"warm":p.a.bar>=34});
            if i >= 2
                && legs[i - 2].a.bar >= 34
                && legs[i - 2].b.bar == legs[i - 1].a.bar
                && legs[i - 1].b.bar == p.a.bar
            {
                let q = legs[i - 2];
                let (a, h, v) = strength(i - 2);
                f["prior"] = json!({"from":rows[q.a.bar].0,"to":rows[q.b.bar].0,"price":q.b.price,"area":a,"peak":h,"dif":v*dir});
                if a > 0. && h > 0. {
                    f["votes"] =
                        json!(usize::from(area < a) + usize::from(peak < h) + usize::from(dif < v));
                }
            }
            if let Some(z) = zones.iter().rev().find(|z| z.first + 2 <= i) {
                let known = legs[z.first + 2].known;
                let gap = (p.low() - z.hi).max(z.lo - p.high()).max(0.);
                let mut zone = json!({"low":z.lo,"high":z.hi,"gap":gap,"known":rows[known].0});
                let crossed = |v: f64| if p.b.top { v <= z.hi } else { v >= z.lo };
                if !crossed(p.b.price) && known < p.b.bar && gap == 0. {
                    zone["held_at_lock"] = json!(crossed(rows[p.known].4));
                    zone["reclaim"] = json!((p.b.bar..=p.known)
                        .find(|&k| crossed(rows[k].4))
                        .map(|k| rows[k].0));
                }
                f["zone"] = zone;
            }
            out["pens"][i]["force"] = f;
        }
    }
}
