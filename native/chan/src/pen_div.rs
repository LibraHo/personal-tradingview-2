//! Local MACD comparisons for chart labels only. No zone or trading event.
use super::{json, signals::Momentum, Row, Session, Value};

struct Turn {
    bar: usize,
    top: bool,
    known: Option<usize>,
}

impl Session {
    pub(super) fn locked_pen_divergences(&self) -> Vec<Value> {
        let legs = &self.pens.legs;
        let Some(first) = legs.first() else {
            return vec![];
        };
        let mut turns = vec![Turn {
            bar: first.a.bar,
            top: first.a.top,
            known: None,
        }];
        turns.extend(legs.iter().map(|p| Turn {
            bar: p.b.bar,
            top: p.b.top,
            known: Some(p.known),
        }));
        compare(&self.rows, &self.momentum, &turns)
    }
}

/// Use only the displayed reference path. A reference turn has no lock timestamp.
pub fn reference_pen_divergences(rows: &[Row], anchors: &[(usize, usize)]) -> Vec<Value> {
    if anchors.len() < 4
        || anchors
            .iter()
            .any(|&(i, k)| i >= rows.len() || !matches!(k, 2 | 3))
    {
        return vec![];
    }
    let mut macd = Momentum::default();
    for r in rows {
        macd.push(r.4);
    }
    let turns: Vec<_> = anchors
        .iter()
        .map(|&(bar, kind)| Turn {
            bar,
            top: kind == 2,
            known: None,
        })
        .collect();
    compare(rows, &macd, &turns)
}

fn compare(rows: &[Row], macd: &Momentum, turns: &[Turn]) -> Vec<Value> {
    let price = |t: &Turn| if t.top { rows[t.bar].2 } else { rows[t.bar].3 };
    let mut out = vec![];
    for w in turns.windows(4) {
        let [a, b, c, d] = w else { unreachable!() };
        if a.bar < 34
            || w.windows(2).any(|p| {
                p[0].bar >= p[1].bar
                    || p[0].top == p[1].top
                    || (if p[1].top {
                        price(&p[1]) <= price(&p[0])
                    } else {
                        price(&p[1]) >= price(&p[0])
                    })
            })
        {
            continue;
        }
        let dir = if d.top { 1. } else { -1. };
        if (price(d) - price(b)) * dir <= 0. {
            continue;
        }
        let pending = d.known.is_none() && d.bar == turns.last().unwrap().bar;
        if pending
            && rows[d.bar + 1..].iter().any(|r| {
                if d.top {
                    r.2 > price(d)
                } else {
                    r.3 < price(d)
                }
            })
        {
            continue;
        }
        let strength = |start, end| macd.directional_strength(start, end, dir);
        let (old, h0, v0) = strength(a.bar, b.bar);
        let (area, h, v) = strength(c.bar, d.bar);
        let votes = usize::from(area < old) + usize::from(h < h0) + usize::from(v < v0);
        if old <= 0. || votes == 0 {
            continue;
        }
        out.push(
            json!({"time":rows[d.bar].0,"price":price(d),"side":if d.top {"top"}else{"bottom"},
            "known_bar":d.known.map(|i|rows[i].0),"pending":pending,"prior_price":price(b),
            "from":rows[a.bar].0,"to":rows[b.bar].0,"start":rows[c.bar].0,
            "area_ratio":area/old,"peak_ratio":h/h0,"dif":v*dir,"base_dif":v0*dir,"votes":votes}),
        );
    }
    out
}

#[test]
fn mirrored_reference_turns_need_no_center_and_only_tail_can_extend() {
    for dir in [1., -1.] {
        let mut rows = vec![(0, 100., 100., 100., 100., None); 35];
        for step in [
            4., 8., 12., 16., 20., 15., 10., 5., 0., 1., 2., 3., 4., 5., 6., 7., 8., 6., 25.,
        ] {
            let x = 100. + step * dir;
            rows.push((0, x, x, x, x, None));
        }
        for (i, r) in rows.iter_mut().enumerate() {
            r.0 = i as i64;
        }
        // A higher high / lower low on a wick, with weaker closes.
        if dir > 0. {
            rows[51].2 = 121.;
        } else {
            rows[51].3 = 79.;
        }
        let k = if dir > 0. { 2 } else { 3 };
        let turns = [(34, 5 - k), (39, k), (44, 5 - k), (51, k), (52, 5 - k)];
        let run = |n, m| reference_pen_divergences(&rows[..n], &turns[..m]);
        assert!(run(52, 3).is_empty());
        let pending = run(52, 4);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["time"], 51);
        assert_eq!(pending[0]["side"], if k == 2 { "top" } else { "bottom" });
        assert_eq!(pending[0]["pending"], true);
        assert!(pending[0]["known_bar"].is_null());
        assert!(run(54, 4).is_empty());
        assert_eq!(run(54, 5)[0]["pending"], false);
        assert!(run(51, 4).is_empty());
        assert!(reference_pen_divergences(&rows, &turns[1..4]).is_empty());
    }
}
