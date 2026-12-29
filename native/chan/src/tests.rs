use super::*;

fn bar(i: usize, price: f64) -> Row {
    (i as i64, price, price, price, price, None)
}

fn wave(prices: &[f64]) -> Vec<Row> {
    let mut rows = vec![bar(0, (prices[0] + prices[1]) / 2.)];
    for pair in prices.windows(2) {
        for step in 0..4 {
            rows.push(bar(
                rows.len(),
                pair[0] + (pair[1] - pair[0]) * step as f64 / 4.,
            ));
        }
    }
    rows
}

#[test]
fn lock_clocks_and_third_point_lifecycle() {
    for sign in [1., -1.] {
        let mut rows =
            wave(&[12., 6., 11., 7., 10., 8., 14., 12., 16., 11.].map(|p| 20. + sign * p));
        let short = analyze(&rows[..10]);
        assert_eq!(short["pens"], json!([]));
        assert_eq!(short["fractals"][0]["first_seen_at"], 2);
        assert_eq!(short["fractals"][0]["known_bar"], 2);
        let old = analyze(&rows[..11]);
        assert_eq!(old["pens"][0]["to"], 5);
        assert_eq!(old["pens"][0]["known_bar"], 10);
        assert_eq!(old["pens"][0]["lag_bars"], 5);
        assert_eq!(analyze(&rows[..18])["centers"], json!([]));
        let c = &analyze(&rows[..19])["centers"][0];
        assert_eq!(c["known_bar"], 18);
        assert_eq!(c["low"], (20. + 7. * sign).min(20. + 11. * sign));
        assert_eq!(analyze(&rows[..34])["signals"], json!([]));
        let out = analyze(&rows[..35]);
        assert_eq!(out["centers"][0]["exit"]["known_bar"], 34);
        let zone = &out["centers"][0];
        let before = analyze(&rows[..34]);
        let updates = zone["updates"].as_array().unwrap();
        assert_eq!(
            &updates[..updates.len() - 1],
            before["centers"][0]["updates"].as_array().unwrap()
        );
        assert_eq!(zone["range_known_bar"], 34);
        assert_eq!(zone["seed_dd"], c["seed_dd"]);
        assert_eq!(zone["seed_gg"], c["seed_gg"]);
        let outer = if sign > 0. { "gg" } else { "dd" };
        assert_eq!(before["centers"][0][outer], 20. + 14. * sign);
        assert_eq!(zone[outer], 20. + 12. * sign);
        assert_eq!(
            out["signals"][0]["kind"],
            if sign > 0. { "三买" } else { "三卖" }
        );
        assert_eq!(out["signals"][0]["state"], "confirmed");
        assert_eq!(out["signals"][0]["known_bar"], 34);
        // An equal candle can extend the right group without delaying the signal.
        let mut tied = rows[..35].to_vec();
        tied.push(bar(35, rows[34].4));
        assert_eq!(analyze(&tied)["signals"][0], out["signals"][0]);
        let k = rows.len();
        rows.push(bar(k, 20. + 11. * sign));
        let new = analyze(&rows);
        assert_eq!(new["pens"][0], old["pens"][0]);
        assert_eq!(new["signals"][0]["state"], "invalid");
        assert_eq!(new["signals"][0]["invalidated_at"], k);
        assert_eq!(new["signals"][0]["known_bar"], 34);
    }
}

#[test]
fn incremental_and_revised_match_batch() {
    let mut s = Session::default();
    let mut rows = wave(&[
        12., 6., 11., 7., 10., 8., 14., 12., 16., 11., 18., 6., 15., 11., 22., 3., 15.,
    ]);
    let full = analyze(&rows);
    for i in 1..=rows.len() {
        let batch = analyze(&rows[..i]);
        assert_eq!(batch["profile"], "locked-new-pen-v2");
        assert_eq!(batch, s.update(&rows[..i]));
        assert_eq!(batch["signals"], Value::Array(s.signals(&rows[..i])));
        for key in ["pens", "segments", "fractals", "divergences"] {
            let at: Vec<_> = full[key]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| v["known_bar"].as_u64().unwrap() < i as u64)
                .collect();
            assert_eq!(batch[key], json!(at), "{key}, prefix {i}");
        }
    }
    rows[5] = bar(5, 30.);
    assert_eq!(s.update(&rows), analyze(&rows));
    assert_ne!(s.update(&rows), full);
    assert_eq!(s.update(&rows[12..36]), analyze(&rows[12..36]));
}

#[test]
fn initial_envelope_keeps_first_tied_extreme() {
    let r = [
        (1, 2., 4., 1., 3., None),
        (2, 2., 4., 2., 3., None),
        (3, 2., 3., 2., 2., None),
        bar(4, 5.),
    ];
    let b = &analyze(&r)["blocks"][0];
    assert_eq!(b["high_at"], 1);
    assert_eq!(b["low_at"], 1);
    assert_eq!(b["known_bar"], 4);
}

#[test]
fn bad_input_resets_state_and_does_not_invent_signals() {
    let mut s = Session::default();
    let rows = wave(&[12., 6., 11., 7., 10., 8., 14., 12., 16., 11.]);
    let base = s.update(&rows);
    for bad in [
        bar(0, 20.),
        bar(45, f64::NAN),
        (45, 2., 3., 1., 4., None),
        (45, 2., 3., 1., 2., Some(-1.)),
    ] {
        let mut input = rows.clone();
        input.push(bad);
        let bad = s.update(&input);
        assert_eq!(bad["error"], "invalid_bars");
        assert_eq!(bad["profile"], "locked-new-pen-v2");
        assert!(s.signals(&input).is_empty());
        assert_eq!(s.update(&rows), base);
    }
}

fn legs(p: &[f64]) -> Vec<Leg> {
    let pivot = |i: usize| Pivot {
        bar: i,
        price: p[i],
        top: if i == 0 { p[0] > p[1] } else { p[i] > p[i - 1] },
        block: i,
        observed: i,
    };
    (0..p.len() - 1)
        .map(|i| Leg {
            a: pivot(i),
            b: pivot(i + 1),
            known: i + 1,
        })
        .collect()
}

#[test]
fn feature_gap_waits_for_reverse_fractal_and_cancels_on_break() {
    let rows: Vec<_> = (0..20).map(|i| bar(i, 1.)).collect();
    for dir in [1., -1.] {
        let with_gap = legs(&[0., 4., 2., 9., 6., 8., 2., 5., 3., 6.].map(|p| 10. + dir * p));
        assert!(segments::build(&rows, &with_gap[..8]).1.is_empty());
        let seg = &segments::build(&rows, &with_gap).1[0];
        assert_eq!(seg["known_bar"], 9);
        assert_eq!(seg["feature_known_bar"], 6);
        assert_eq!(seg["to"], 3);
        let cancelled = legs(&[0., 4., 2., 9., 6., 8., 2., 5., 3., 10.].map(|p| 10. + dir * p));
        assert!(segments::build(&rows, &cancelled).1.is_empty());
        let no_gap = legs(&[0., 4., 2., 9., 3., 8., 2.].map(|p| 10. + dir * p));
        let direct = &segments::build(&rows, &no_gap).1[0];
        assert_eq!(direct["known_bar"], 6);
        assert_eq!(direct["reason"], "feature_fractal");
    }
}
#[test]
fn first_break_waits_for_the_opposite_leg_to_clear_the_engulfing_end() {
    let rows: Vec<_> = (0..16).map(|i| bar(i, 1.)).collect();
    for dir in [1., -1.] {
        let path = |p: &[f64]| legs(&p.iter().map(|x| 20. + dir * x).collect::<Vec<_>>());
        // First reversal [1, 9] spans the left feature [3, 6]. Do not
        // collapse them across the tentative turn or backdate the proof.
        let direct = path(&[0., 6., 3., 9., 1., 5., -2., 3., -4.]);
        for i in 0..6 {
            assert!(segments::build(&rows, &direct[..i]).1.is_empty());
        }
        let first = &segments::build(&rows, &direct[..6]).1[0];
        assert_eq!(first["to"], 3);
        assert_eq!(first["known_bar"], 6);
        assert_eq!(first["witness_leg"], 5);
        assert_eq!(first["reason"], "first_reversal_break");
        assert_eq!(segments::build(&rows, &direct).1[0], *first);

        // Touching the endpoint does not clear it. A later strict break can.
        let later = path(&[0., 6., 3., 9., 1., 5., 1., 4., -2.]);
        assert!(segments::build(&rows, &later[..7]).1.is_empty());
        let final_segment = &segments::build(&rows, &later).1[0];
        assert_eq!(final_segment["known_bar"], 8);
        assert_eq!(final_segment["to"], 3);
        // A fresh extreme in the original direction cancels the candidate.
        let resumed = path(&[0., 6., 3., 9., 1., 5., 2., 10., -2.]);
        assert!(segments::build(&rows, &resumed).1.is_empty());
    }
}

#[test]
fn confirmed_origin_survives_a_delayed_breakout() {
    let rows: Vec<_> = (0..24).map(|i| bar(i, 1.)).collect();
    for sign in [1., -1.] {
        let path = |p: &[f64]| legs(&p.iter().map(|v| 30. + sign * v).collect::<Vec<_>>());
        // Both inner rebounds stop short of 10. A later 14 clears it,
        // then the opposite sequence needs its own confirmation.
        let data = path(&[15., 5., 8., 0., 10., 6., 9., 7., 9.5, 6.5, 14., 5., 12., 4.]);
        let full = segments::build(&rows, &data).1;
        assert_eq!(full.len(), 2);
        assert_eq!(full[0]["to"], 3);
        assert_eq!(full[1]["from"], 3);
        assert_eq!(full[1]["to"], 10);
        assert_eq!(full[1]["known_bar"], 13);
        for n in 0..=data.len() {
            let expected: Vec<_> = full.iter().filter(|s| s["known_bar"].as_u64().unwrap() <= n as u64)
                .cloned().collect();
            assert_eq!(segments::build(&rows, &data[..n]).1, expected);
        }
        // No anchor at a window boundary or after a missing child leg.
        assert_ne!(segments::build(&rows, &data[3..]).1[0]["from"], 3);
        let mut split = data.clone();
        split[5].a.bar = 20;
        assert!(segments::build(&rows, &split).1.iter().all(|s| s["from"] != 3));
    }
}

#[test]
fn touch_is_neither_a_positive_seed_nor_a_valid_exit() {
    assert!(centers::find(&legs(&[0., 3., 2., 3.])).len() == 1);
    assert!(centers::find(&legs(&[0., 3., -2., 0.])).is_empty());
    let xs = legs(&[12., 6., 11., 7., 10., 8., 14., 11.]);
    assert!(!centers::find(&xs)[0].exited);
}

#[test]
fn recursive_features_do_not_relabel_chart_periods() {
    // Expand each swing into three overlapping children. The nested
    // structure is inferred entirely within a single timestamp sequence.
    let mut points = vec![
        10., 24., 16., 30., 18., 26., 12., 24., 17., 31., 16., 27., 10.,
    ];
    for scale in [0.51, 0.55] {
        let mut next = vec![points[0]];
        for p in points.windows(2) {
            let span = p[1] - p[0];
            next.extend([p[0] + span * scale, p[0] + span * (1. - scale), p[1]]);
        }
        points = next;
    }
    let rows = wave(&points);
    let value = analyze(&rows);
    let levels = value["levels"].as_array().unwrap();
    assert!(
        levels.len() >= 2,
        "{} segments",
        value["segments"].as_array().unwrap().len()
    );
    assert!(!levels[0]["centers"].as_array().unwrap().is_empty());
    for parent in levels[1]["segments"].as_array().unwrap() {
        let witness = parent["witness_leg"].as_u64().unwrap() as usize;
        assert!(
            parent["known_bar"].as_i64() >= levels[0]["segments"][witness]["known_bar"].as_i64()
        );
        assert!(parent["last_leg"].as_u64().unwrap() >= parent["first_leg"].as_u64().unwrap() + 2);
    }
}

#[test]
fn mirrored_trend_and_pullback_signals_require_a_witness() {
    for sign in [1., -1.] {
        let p = [
            12., 16., 14., 17., 8., 11., 9., 10., 7., 9., 8., 10., 9., 11., 8.,
        ]
        .map(|x| 30. + x * sign);
        let mut rows: Vec<_> = (0..41).map(|i| bar(i, 30. + 17. * sign)).collect();
        for mut row in wave(&p) {
            row.0 += 41;
            rows.push(row);
        }
        let full = analyze(&rows);
        let signals = full["signals"].as_array().unwrap();
        let names = if sign > 0. {
            ["三卖", "一买", "二买", "类二买"]
        } else {
            ["三买", "一卖", "二卖", "类二卖"]
        };
        assert_eq!(signals.len(), names.len());
        let mut session = Session::default();
        for (signal, kind) in signals.iter().zip(names) {
            assert_eq!(signal["kind"], kind);
            let k = signal["known_bar"].as_u64().unwrap() as usize;
            assert!(k > signal["time"].as_u64().unwrap() as usize);
            assert!(!session
                .signals(&rows[..k])
                .iter()
                .any(|x| x["kind"] == kind));
            assert!(session
                .signals(&rows[..=k])
                .iter()
                .any(|x| x["kind"] == kind && x["state"] == "confirmed"));
        }
        let trend = full["divergences"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["trend"] == true)
            .unwrap();
        assert_eq!(trend["time"], signals[1]["time"]);
        for point in &signals[1..=2] {
            let pivot = point["time"].as_u64().unwrap() as usize;
            let lock = point["known_bar"].as_u64().unwrap() as usize;
            let before = analyze(&rows[..lock]);
            let previews = before["previews"].as_array().unwrap();
            assert!(
                previews
                    .iter()
                    .any(|p| p["kind"] == point["kind"] && p["time"] == pivot),
                "missing {:?} before lock in {previews:?}",
                point["kind"]
            );
            if point["time"] == trend["time"] {
                let div = previews
                    .iter()
                    .find(|p| p["kind"] == if sign > 0. { "底背" } else { "顶背" })
                    .unwrap();
                let metrics = &div["metrics"];
                assert!(metrics["area_ratio"].as_f64().unwrap() < 1.);
                assert_eq!(
                    div["sensitivity"],
                    if metrics["votes"].as_u64().unwrap() >= 2 {
                        "balanced"
                    } else {
                        "early"
                    }
                );
            }
        }
        let aux = &trend["auxiliary"];
        assert!(aux["sma5_10_area"].as_f64().unwrap() > 0.);
        assert!(aux["base_sma5_10_area"].as_f64().unwrap() > 0.);
        for key in ["dif_zero_bar", "hist_zero_bar", "dea_zero_bar"] {
            if let Some(t) = aux[key].as_i64() {
                assert!(t > trend["to"].as_i64().unwrap());
                assert!(t <= trend["start"].as_i64().unwrap());
            }
        }
        assert!(trend["area"].as_f64().unwrap() < trend["base"].as_f64().unwrap());
        assert!(analyze(&rows[41..])["divergences"]
            .as_array()
            .unwrap()
            .is_empty());
    }
}

#[test]
fn report_omits_only_raw_block_details() {
    let mut rows = wave(&[12., 6., 11., 7., 10., 8., 14., 12., 16., 11.]);
    rows.push(bar(rows.len(), 11.));
    for n in 0..=rows.len() {
        let mut full = analyze(&rows[..n]);
        assert!(full.as_object_mut().unwrap().remove("blocks").is_some());
        assert_eq!(analyze_for_report(&rows[..n]), full);
    }
    rows[2].4 = f64::NAN;
    let mut invalid = analyze(&rows);
    invalid.as_object_mut().unwrap().remove("blocks");
    assert_eq!(analyze_for_report(&rows), invalid);
}

fn ranges(bounds: &[(i32, i32)], sign: f64) -> Vec<Row> {
    bounds
        .iter()
        .enumerate()
        .map(|(i, &(lo, hi))| {
            let a = 40. + sign * f64::from(lo);
            let b = 40. + sign * f64::from(hi);
            (i as i64, a, a.max(b), a.min(b), b, Some(1.))
        })
        .collect()
}

#[test]
fn rejects_contained_and_equal_center_ranges_before_locking() {
    // At 5 the apparent high is inside the low at 1 (or tied to its high).
    // Accepting it would prevent 6 from extending the original low.
    for sign in [1., -1.] {
        for high in [9, 12] {
            let rows = ranges(
                &[
                    (6, 15),
                    (2, 12),
                    (6, 16),
                    (9, 20),
                    (5, 7),
                    (7, high),
                    (1, 5),
                    (4, 8),
                    (6, 11),
                    (8, 15),
                    (10, 19),
                    (8, 12),
                    (7, 11),
                    (6, 10),
                    (4, 7),
                    (5, 8),
                    (6, 9),
                ],
                sign,
            );
            let a = analyze(&rows);
            assert_eq!(a["fractals"][3]["time"], 5);
            assert_eq!(a["fractals"][3]["role"], "unordered");
            assert_eq!(a["pens"][0]["from"], 6);
            assert_eq!(a["pens"][0]["to"], 10);
        }
    }
}

#[test]
fn rechecks_both_bounds_on_same_kind_extension() {
    for sign in [1., -1.] {
        let rows = ranges(
            &[
                (6, 9),
                (5, 8),
                (6, 9),
                (7, 10),
                (8, 11),
                (9, 12),
                (2, 9),
                (4, 14),
                (1, 8),
                (0, 6),
                (1, 7),
                (2, 8),
            ],
            sign,
        );
        let a = analyze(&rows);
        assert_eq!(a["fractals"][3]["time"], 7);
        assert_eq!(a["fractals"][3]["role"], "unordered");
        assert_eq!(a["pens"][0]["from"], 1);
        assert_eq!(a["pens"][0]["to"], 5);
        assert_eq!(a["pens"][0]["known_bar"], 10);
    }
}

#[test]
fn reconsiders_only_the_unlocked_initial_pair() {
    for sign in [1., -1.] {
        // At 5, pivot 3 is too close. Pivot 1 is the eligible initial endpoint.
        let a: Vec<_> = [9., 11., 6., 13., 8., 4., 6., 8., 10., 14., 11., 9.]
            .iter()
            .enumerate()
            .map(|(i, x)| bar(i, 20. + sign * x))
            .collect();
        let recovered = analyze(&a);
        assert_eq!(recovered["pens"][0]["from"], 1);
        assert_eq!(recovered["pens"][0]["to"], 5);
        assert_eq!(recovered["fractals"][3]["role"], "reanchor");
        // The higher top at 7 is ineligible against 5. Once 11 extends 5,
        // it supplies the stronger admissible origin before the first lock.
        let b: Vec<_> = [
            8., 12., 10., 8., 6., 4., 8., 15., 12., 9., 6., 3., 6., 8., 10., 12., 11., 10., 9., 2.,
            5., 8., 12., 16., 13.,
        ]
        .iter()
        .enumerate()
        .map(|(i, x)| bar(i, 20. + sign * x))
        .collect();
        let mut session = Session::default();
        let pending = session.update(&b[..12]);
        assert_eq!(pending["tail"]["time"], 5);
        let shifted = session.update(&b[..13]);
        assert_eq!(shifted["tail"]["time"], 11);
        assert_eq!(shifted["fractals"][3]["role"], "reanchor");
        assert_eq!(shifted["pens"], json!([]));
        let locked = session.update(&b[..17]);
        assert_eq!(locked["pens"][0]["from"], 7);
        assert_eq!(locked["pens"][0]["to"], 11);
        assert_eq!(locked["pens"][0]["known_bar"], 16);
        assert_eq!(session.update(&b)["pens"][0], locked["pens"][0]);
    }
}

#[test]
fn provisional_retests_use_separate_clocks_and_never_reach_monitoring() {
    for sign in [1., -1.] {
        let rows = wave(&[12., 6., 11., 7., 10., 8., 14., 12., 16., 11.].map(|p| 20. + sign * p));
        let kind = if sign > 0. { "三买" } else { "三卖" };
        let mut session = Session::default();
        for i in 1..=rows.len() {
            let batch = analyze(&rows[..i]);
            assert_eq!(session.update(&rows[..i]), batch);
            assert_eq!(
                session.signals(&rows[..i]),
                batch["signals"].as_array().unwrap().clone()
            );
            let point = batch["previews"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["kind"] == kind);
            if i == 30 || i == 31 {
                let p = point.expect("retest before lock");
                assert_eq!(p["time"], 29);
                assert_eq!(p["as_of"], i - 1);
                assert_eq!(p["state"], "pending");
                assert_eq!(p["sensitivity"], if i == 30 { "early" } else { "balanced" });
                assert_eq!(
                    p["fractal_at"],
                    if i == 30 { Value::Null } else { json!(30) }
                );
                assert_eq!(batch["signals"], json!([]));
            }
            if i == 35 {
                assert!(point.is_none());
                assert_eq!(batch["signals"][0]["known_bar"], 34);
            }
        }
        let mut broken = rows[..31].to_vec();
        broken.push(bar(31, 20. + 9. * sign));
        assert!(!analyze(&broken)["previews"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["kind"] == kind));
    }
}

#[test]
fn overlapping_envelopes_allow_observation_but_not_a_locked_second() {
    for sign in [1., -1.] {
        let prices = [
            10.5, 16., 14., 17., 8., 11., 9., 10., 7., 13., 12., 16., 10., 15.,
        ]
        .map(|x| 30. + x * sign);
        let mut rows: Vec<_> = (0..41).map(|i| bar(i, 30. + 17. * sign)).collect();
        for mut r in wave(&prices) {
            r.0 += 41;
            rows.push(r)
        }
        let [first, second, third] = if sign > 0. {
            ["一买", "二买", "三买"]
        } else {
            ["一卖", "二卖", "三卖"]
        };
        let full = analyze(&rows);
        let cand = full["swing_candidates"].as_array().unwrap();
        assert_eq!(cand.len(), 2);
        assert_eq!(cand[0]["kind"], first);
        assert_eq!(cand[1]["kind"], second);
        assert_eq!(cand[1]["parent_time"], cand[0]["time"]);
        let signals = Session::default().signals(&rows);
        assert!(!signals
            .iter()
            .any(|p| p["kind"] == second || p["kind"] == first));
        let locked = signals.iter().find(|p| p["kind"] == third).unwrap();
        assert_eq!(cand[1]["time"], locked["time"]);
        assert_eq!(cand[1]["price"], locked["price"]);
        assert_ne!(cand[1]["boundary"], locked["invalidation"]);
        let at = cand[1]["observed_at"].as_u64().unwrap() as usize;
        assert_eq!(
            analyze(&rows[..at])["swing_candidates"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        rows.push(bar(rows.len(), 30. + 6. * sign));
        assert!(analyze(&rows)["swing_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["invalid_at"] == rows.last().unwrap().0));
    }
}

#[test]
fn force_uses_only_locked_core_and_previous_same_direction() {
    let rows = wave(&[12.,6.,11.,7.,10.,8.,14.,12.,16.,11.,15.,13.,14.,9.,13.,7.,12.,10.,13.,9.,15.]);
    let out = analyze(&rows);
    let legs = out["pens"].as_array().unwrap();
    assert!(legs.len()>14);
    assert!(legs[1]["force"]["zone"].is_null());
    assert_eq!(legs[2]["force"]["zone"]["known"],18);
    assert!(legs[2]["force"]["votes"].is_null());
    assert!(legs.iter().any(|p|p["force"]["votes"].is_number()));
    for (i,p) in legs.iter().enumerate() {
        let at=p["known_bar"].as_u64().unwrap() as usize;
        assert_eq!(analyze(&rows[..=at])["pens"][i]["force"],p["force"]);
        if let Some(prior)=p["force"]["prior"].as_object() {
            assert_eq!(prior["to"],legs[i-2]["to"]);
        }
    }
}
