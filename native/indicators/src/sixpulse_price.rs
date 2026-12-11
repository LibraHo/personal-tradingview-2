//! SixPulse trial-close evaluator. A forecast freezes the completed bars, then evaluates
//! hypothetical closes while preserving the current candle's observed range.
use crate::{
    extra::Bar,
    sixpulse::{self, smooth, Series},
    window_total, SumMode,
};

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Forecast {
    periods: [f64; 19],
    close: f64,
    fast: f64,
    slow: f64,
    dea: f64,
    oscillators: [[f64; 4]; 2], // observed low/high, previous first/second smoothing
    strength: [[f64; 2]; 2],
    momentum: [[f64; 4]; 2],
    means: [[f64; 2]; 4], // accumulated sum and the term to expire
    bbi_ready: f64,
    current: [f64; 3], // low, high, close
}

impl Default for Forecast {
    fn default() -> Self {
        Self {
            periods: [0.0; 19],
            close: 0.0,
            fast: 0.0,
            slow: 0.0,
            dea: 0.0,
            oscillators: [[0.0; 4]; 2],
            strength: [[0.0; 2]; 2],
            momentum: [[0.0; 4]; 2],
            means: [[0.0; 2]; 4],
            bbi_ready: 0.0,
            current: [0.0; 3],
        }
    }
}

fn next(old: f64, value: f64, period: f64, exponential: bool) -> f64 {
    if old.is_nan() {
        return value;
    }
    let alpha = if exponential {
        2.0 / (period + 1.0)
    } else {
        1.0 / period
    };
    old + (value - old) * alpha
}
fn ratio(a: f64, b: f64) -> f64 {
    if b == 0.0 {
        f64::NAN
    } else {
        100.0 * a / b
    }
}

impl Forecast {
    pub fn new(bars: &[Bar], periods: &[usize; 19], browser: bool, sum: SumMode) -> Option<Self> {
        let (current, history) = bars.split_last()?;
        let last = history.last()?;
        let p = *periods;
        let close: Series = history.iter().map(|b| Some(b.close)).collect();
        let changes: Series = (0..history.len())
            .map(|i| {
                i.checked_sub(1)
                    .map(|j| history[i].close - history[j].close)
            })
            .collect();
        let magnitude: Series = changes.iter().map(|v| v.map(f64::abs)).collect();
        let up: Series = changes.iter().map(|v| v.map(|d| d.max(0.0))).collect();
        let lines = sixpulse::calculate(history, periods, sum);
        let tail = |v: &[Option<f64>]| {
            let val = if browser {
                v.iter().rev().find_map(|x| *x)
            } else {
                v.last().copied().flatten()
            };
            val.unwrap_or(f64::NAN)
        };
        let oscillator = |n: usize, first: usize, second: usize| {
            let (low, high) = if bars.len() < n {
                (f64::NAN, f64::NAN)
            } else {
                bars[bars.len() - n..]
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), b| {
                        (l.min(b.low), h.max(b.high))
                    })
            };
            [low, high, tail(&lines[first]), tail(&lines[second])]
        };
        let strength = [p[6], p[7]].map(|n| {
            [
                tail(&smooth(&up, n, false)),
                tail(&smooth(&magnitude, n, false)),
            ]
        });
        let momentum = [(p[15], p[16]), (p[17], p[18])].map(|(n, m)| {
            let signed = smooth(&changes, n, true);
            let abs = smooth(&magnitude, n, true);
            [
                tail(&signed),
                tail(&abs),
                tail(&smooth(&signed, m, true)),
                tail(&smooth(&abs, m, true)),
            ]
        });
        let means = [p[11], p[12], p[13], p[14]].map(|n| {
            if browser {
                let total = history.iter().enumerate().fold(0.0, |s, (i, b)| {
                    let v = s + b.close;
                    if i >= n {
                        v - history[i - n].close
                    } else {
                        v
                    }
                });
                [
                    total,
                    if history.len() >= n {
                        history[history.len() - n].close
                    } else {
                        0.0
                    },
                ]
            } else {
                let start = history.len().saturating_sub(n - 1);
                [
                    window_total(close[start..].iter().copied(), sum).unwrap_or(0.0),
                    0.0,
                ]
            }
        });
        Some(Self {
            periods: p.map(|n| n as f64),
            close: last.close,
            fast: tail(&smooth(&close, p[0], true)),
            slow: tail(&smooth(&close, p[1], true)),
            dea: tail(&lines[8]),
            oscillators: [oscillator(p[3], 9, 10), oscillator(p[8], 13, 14)],
            strength,
            momentum,
            means,
            bbi_ready: if p[11..15].iter().all(|&n| n <= bars.len()) {
                1.0
            } else {
                0.0
            },
            current: [current.low, current.high, current.close],
        })
    }

    pub fn breakpoints(&self) -> Vec<f64> {
        let mut points = vec![0.0, self.close, self.current[0], self.current[1]];
        for range in self.oscillators {
            points.extend([range[0], range[1]]);
        }
        points.retain(|v| v.is_finite());
        points.sort_by(f64::total_cmp);
        points.dedup_by(|a, b| *a == *b);
        points
    }

    // NaN denotes a missing point. Votes use the divided original values, while
    // candidate roots use the affine margins after clearing positive denominators.
    pub fn evaluate(&self, price: f64, sum: SumMode) -> ([f64; 6], [f64; 6]) {
        let p = &self.periods;
        let diff = next(self.fast, price, p[0], true) - next(self.slow, price, p[1], true);
        let dea = next(self.dea, diff, p[2], true);
        let delta = price - self.close;
        let oscillator = |i: usize, first, second| {
            let [low, high, old1, old2] = self.oscillators[i];
            if low.is_nan() {
                return (f64::NAN, f64::NAN, 0.0);
            }
            let high = high.max(price);
            let low = low.min(price);
            let width = high - low;
            let a = next(
                old1,
                ratio(price - if i == 1 { high } else { low }, width),
                first,
                false,
            );
            let b = next(old2, a, second, false);
            (a, b, width)
        };
        let (k, d, kwidth) = oscillator(0, p[4], p[5]);
        let (lwr1, lwr2, lwidth) = oscillator(1, p[9], p[10]);
        let rsi = std::array::from_fn::<_, 2, _>(|i| {
            let [up, abs] = self.strength[i];
            [
                next(up, delta.max(0.0), p[6 + i], false),
                next(abs, delta.abs(), p[6 + i], false),
            ]
        });
        let mtm = std::array::from_fn::<_, 2, _>(|i| {
            let [signed, absolute, second_s, second_a] = self.momentum[i];
            let (n, m) = (p[15 + i * 2], p[16 + i * 2]);
            [
                next(second_s, next(signed, delta, n, true), m, true),
                next(second_a, next(absolute, delta.abs(), n, true), m, true),
            ]
        });
        let bbi = if self.bbi_ready == 1.0 {
            window_total(
                self.means
                    .iter()
                    .enumerate()
                    .map(|(i, [total, expired])| Some((total + price - expired) / p[11 + i])),
                sum,
            )
            .unwrap()
                / 4.0
        } else {
            f64::NAN
        };
        let pair = |[[a, b], [c, d]]: [[f64; 2]; 2]| [ratio(a, b), ratio(c, d)];
        let cross = |[[a, b], [c, d]]: [[f64; 2]; 2]| {
            if b == 0.0 || d == 0.0 {
                f64::NAN
            } else {
                a * d - c * b
            }
        };
        let votes = [
            [diff, dea],
            [k, d],
            pair(rsi),
            [lwr1, lwr2],
            [price, bbi],
            pair(mtm),
        ]
        .map(|[a, b]| {
            if a.is_nan() || b.is_nan() {
                f64::NAN
            } else if a > b {
                1.0
            } else {
                0.0
            }
        });
        (
            votes,
            [
                diff - dea,
                (k - d) * kwidth,
                cross(rsi),
                (lwr1 - lwr2) * lwidth,
                price - bbi,
                cross(mtm),
            ],
        )
    }
}

impl Forecast {
    fn grid_locations(&self, tick: f64, sum: SumMode) -> Vec<f64> {
        let points = self.breakpoints();
        let mut locations = points.clone();
        for (i, &left) in points.iter().enumerate() {
            let last = i + 1 == points.len();
            let right = points
                .get(i + 1)
                .copied()
                .unwrap_or_else(|| left + self.current[2].max(1.0));
            let (x, y) = (
                left + (right - left) / 4.0,
                left + 3.0 * (right - left) / 4.0,
            );
            let a = self.evaluate(x, sum).1;
            let b = self.evaluate(y, sum).1;
            for (a, b) in a.into_iter().zip(b) {
                let diff = b - a;
                if a.is_nan() || b.is_nan() || diff.abs() <= 1e-12 * a.abs().max(b.abs()).max(1e-15)
                {
                    continue;
                }
                let root = x - a * (y - x) / diff;
                if root >= left - tick && (last || root <= right + tick) {
                    locations.push(root);
                }
            }
        }
        locations
    }

    pub fn chart_indices(&self, tick: f64) -> Vec<f64> {
        use std::collections::HashSet;
        let mut seen = HashSet::new();
        let mut indices = Vec::new();
        for price in self.grid_locations(tick, SumMode::Plain) {
            let index = (price / tick).floor();
            if !index.is_finite() || index.abs() > 9_007_199_254_740_991.0 {
                continue;
            }
            for offset in -2..=2 {
                let i = index + offset as f64;
                if i > 0.0 && seen.insert(i.to_bits()) {
                    indices.push(i);
                }
            }
        }
        indices
    }

    // The plan API uses a fixed cent, Python's per-version summation and its lower-price tie break.
    // Err indicates a grid outside f64's exact-integer range and requests Python's bigint adapter.
    pub fn plan_boundary(&self, red: bool, required: f64, sum: SumMode) -> Result<Option<f64>, ()> {
        use std::collections::{BTreeSet, HashMap};
        let mut candidates = BTreeSet::new();
        let mut add = |price: f64| -> Result<(), ()> {
            let cent = (price * 100.0).floor();
            if !cent.is_finite() || cent.abs() >= 4_503_599_627_370_496.0 {
                return Err(());
            }
            let index = cent as i64;
            candidates.extend((index - 2).max(1)..=index + 2);
            Ok(())
        };
        for price in self.grid_locations(0.01, sum) {
            add(price)?;
        }
        let mut memo = HashMap::new();
        let mut matches = |i: i64| -> Option<bool> {
            *memo.entry(i).or_insert_with(|| {
                if i <= 0 {
                    return None;
                }
                let margins = self.evaluate(i as f64 / 100.0, sum).1;
                if margins.iter().any(|m| m.is_nan()) {
                    return None;
                }
                Some(margins.into_iter().filter(|v| (*v > 0.0) == red).count() as f64 >= required)
            })
        };
        let mut best = None;
        let mut distance = f64::INFINITY;
        for i in candidates {
            if matches(i) != Some(true)
                || (matches(i - 1) != Some(false) && matches(i + 1) != Some(false))
            {
                continue;
            }
            let value = i as f64 / 100.0;
            let gap = (value - self.current[2]).abs();
            if gap < distance {
                best = Some(value);
                distance = gap;
            }
        }
        Ok(best)
    }
}

pub struct ChartLevel {
    pub price: f64,
    pub red: bool,
    pub names: Vec<usize>,
    pub targets: Vec<usize>,
}

impl Forecast {
    pub fn chart_levels(&self, prices: &[[f64; 3]], targets: &[[f64; 2]]) -> Vec<ChartLevel> {
        use std::collections::HashMap;
        let current = self.current[2];
        let current_votes = self.evaluate(current, SumMode::Plain).0;
        let mut memo = HashMap::new();
        let samples: Vec<_> = prices
            .iter()
            .map(|grid| {
                grid.map(|price| {
                    if price.is_nan() {
                        return [f64::NAN; 6];
                    }
                    *memo
                        .entry(price.to_bits())
                        .or_insert_with(|| self.evaluate(price, SumMode::Plain).0)
                })
            })
            .collect();
        // Stable iteration preserves the first V1 candidate at equal distance.
        let nearest = |matches: &dyn Fn(&[[f64; 6]; 3]) -> bool| {
            (0..samples.len())
                .filter(|&i| matches(&samples[i]))
                .min_by(|&i, &j| {
                    (prices[i][0] - current)
                        .abs()
                        .total_cmp(&(prices[j][0] - current).abs())
                })
        };
        let mut levels = Vec::<ChartLevel>::new();
        let mut append = |i: usize, red: bool, id: usize, emphasis: bool| {
            let price = prices[i][0];
            let index = levels
                .iter()
                .position(|l| l.red == red && l.price == price)
                .unwrap_or_else(|| {
                    levels.push(ChartLevel {
                        price,
                        red,
                        names: Vec::new(),
                        targets: Vec::new(),
                    });
                    levels.len() - 1
                });
            let labels = if emphasis {
                &mut levels[index].targets
            } else {
                &mut levels[index].names
            };
            if !labels.contains(&id) {
                labels.push(id);
            }
        };
        for (name, &vote) in current_votes.iter().enumerate() {
            if vote.is_nan() {
                continue;
            }
            let target = 1.0 - vote;
            if let Some(i) =
                nearest(&|s| s[0][name] == target && s[1..].iter().any(|a| a[name] == vote))
            {
                append(i, target == 1.0, name, false);
            }
        }
        for (id, &[color, threshold]) in targets.iter().enumerate() {
            let count = |votes: &[f64; 6]| {
                if votes.iter().any(|v| v.is_nan()) {
                    f64::NAN
                } else {
                    votes.iter().filter(|&&v| v == color).count() as f64
                }
            };
            if let Some(i) = nearest(&|s| {
                count(&s[0]) >= threshold && s[1..].iter().any(|adj| count(adj) < threshold)
            }) {
                append(i, color == 1.0, id, true);
                for adj in &samples[i][1..] {
                    if count(adj) < threshold {
                        for (j, &vote) in samples[i][0].iter().enumerate() {
                            if vote != adj[j] {
                                append(i, color == 1.0, j, false);
                            }
                        }
                    }
                }
            }
        }
        levels.sort_by(|a, b| b.price.total_cmp(&a.price));
        levels
    }
}
