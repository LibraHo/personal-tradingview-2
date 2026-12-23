//! Display-only MACD extension. Each input row holds close, volume, DIF, DEA
//! and the chart histogram (2 × spread). Never read beyond the current bar.
use super::{Ema, EmaFormula};

const LOW: u8 = 1;
const SECOND: u8 = 2;
const TURN: u8 = 4;
type Input = [f64; 5];
type Output = [f64; 7];

fn range(rows: &[[f64; 5]], column: usize) -> f64 {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for r in rows {
        lo = lo.min(r[column]);
        hi = hi.max(r[column]);
    }
    hi - lo
}

fn calculate(rows: &mut [Input]) -> Vec<Output> {
    let ema = |period| Ema::new(period, EmaFormula::Delta);
    let (mut fast, mut slow, mut smooth) = (ema(3.), ema(9.), ema(3.));
    let (mut obv, mut start, mut last_energy) = (0., 0, None);
    let (mut crosses, mut next_turn, mut count) = (None, 0, 0);
    let mut out = Vec::with_capacity(rows.len());
    for i in 0..rows.len() {
        let [close, volume, dif, dea, hist] = rows[i];
        let [prev, _, prev_dif, prev_dea, prev_hist] = rows[i.saturating_sub(1)];
        let mut signals = 0;
        if dea <= 0. {
            crosses = None;
        } else if i > 0 && prev_dea <= 0. {
            crosses = Some(0);
        }
        if i > 0 && prev_dif <= prev_dea && dif > dea {
            // With DIF above DEA, requiring DIF below zero puts both lines
            // below zero without depending on the instrument's price scale.
            if dif < 0. {
                signals |= LOW;
            }
            if let Some(n) = &mut crosses {
                *n += 1;
                if *n == 2 {
                    signals |= SECOND;
                }
            }
        }
        // REF(MACD,1) = LLV(MACD,20), FILTER(...,10).
        if i >= 19
            && i >= next_turn
            && prev_hist < 0.
            && hist > prev_hist
            && rows[i - 19..i].iter().all(|r| r[4] >= prev_hist)
        {
            signals |= TURN;
            next_turn = i + 11;
        }
        count = if hist == 0. {
            0
        } else if i > 0 && hist.signum() == prev_hist.signum() {
            count + 1
        } else {
            1
        };
        let fib = matches!(count, 1 | 2 | 3 | 5 | 8 | 13 | 21 | 34 | 55);

        // Constant share capital cancels between the smoothed OBV and its
        // 100-bar range. Reuse the consumed volume slot for that smoothed value.
        let mut energy = f64::NAN;
        if volume.is_finite() && volume >= 0. {
            if i > start {
                if close > prev {
                    obv += volume;
                }
                if close < prev {
                    obv -= volume;
                }
            }
            let wave = smooth.update(fast.update(obv) - slow.update(obv));
            rows[i][1] = wave;
            let window = &rows[start.max(i.saturating_sub(99))..=i];
            let amplitude = range(window, 1);
            energy = if amplitude > 0. {
                wave * (range(window, 2) / amplitude) * 0.5
            } else {
                0.
            };
        } else {
            start = i + 1;
            obv = 0.;
            (fast, slow, smooth) = (ema(3.), ema(9.), ema(3.));
        }
        let lamp = last_energy.is_some_and(|v: f64| energy - v > 0.001);
        last_energy = energy.is_finite().then_some(energy);
        out.push([
            energy,
            lamp as u8 as f64,
            signals as f64,
            count as f64,
            fib as u8 as f64,
            (dif >= prev_dif) as u8 as f64,
            (dea >= prev_dea) as u8 as f64,
        ]);
    }
    out
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;
    use std::cell::RefCell;
    thread_local! {
        static ROWS: RefCell<Vec<Input>> = const { RefCell::new(Vec::new()) };
        static RESULT: RefCell<Vec<Output>> = const { RefCell::new(Vec::new()) };
    }
    #[no_mangle]
    pub extern "C" fn fengyun_input(n: usize) -> *mut f64 {
        ROWS.with_borrow_mut(|v| {
            v.resize(n, [0.; 5]);
            v.as_mut_ptr().cast()
        })
    }
    #[no_mangle]
    pub extern "C" fn fengyun_calculate() -> *const f64 {
        RESULT.with_borrow_mut(|result| {
            *result = ROWS.with_borrow_mut(|v| calculate(v));
            result.as_ptr().cast()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(dea: f64, hist: f64) -> Input {
        [10., 1., dea + hist * 0.5, dea, hist]
    }
    #[test]
    fn crosses_require_a_fresh_cycle() {
        let mut rows = [
            -1., -1., -0.1, -0.1, 1., 1., 1., 1., 1., 1., 1., 0., 1., 1., 1.,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, d)| {
            row(
                d,
                if matches!(i, 1 | 3 | 6 | 8 | 10 | 12 | 14) {
                    0.1
                } else {
                    -0.1
                },
            )
        })
        .collect::<Vec<_>>();
        let flags: Vec<_> = calculate(&mut rows)
            .iter()
            .enumerate()
            .filter(|(_, r)| r[2] > 0.)
            .map(|(i, r)| (i, r[2] as u8))
            .collect();
        assert_eq!(flags, [(1, LOW), (3, LOW), (8, SECOND), (14, SECOND)]);
    }
    #[test]
    fn low_cross_requires_negative_dif_on_the_crossing_bar() {
        for scale in [0.01, 1., 100.] {
            for (dif, expected) in [(-0.006, LOW), (0., 0), (0.006, 0)] {
                let mut rows = [
                    row(-0.01 * scale, 0.),
                    [10., 1., dif * scale, -0.01 * scale, 2. * (dif + 0.01) * scale],
                ];
                assert_eq!(calculate(&mut rows)[1][2] as u8, expected);
            }
        }
    }
    #[test]
    fn filter_skips_ten_following_bars() {
        let mut rows = vec![row(-1., -1.); 31];
        for i in [18, 20, 28, 29] {
            rows[i] = row(-1., -(i as f64));
        }
        let turns: Vec<_> = calculate(&mut rows)
            .iter()
            .enumerate()
            .filter(|(_, r)| r[2] as u8 & TURN != 0)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(turns, [19, 30]);
    }
}
