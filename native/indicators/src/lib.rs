//! Numerical routines shared by the browser chart and the scan service.
pub mod advanced;
pub mod averages;
pub mod bollinger;
pub mod comparison;
pub mod directional;
pub mod extra;
#[cfg(target_arch = "wasm32")]
mod extra_browser;
pub mod formula;
#[cfg(target_arch = "wasm32")]
mod formula_browser;
#[cfg(target_arch = "wasm32")]
mod kdj_adhesion;
#[cfg(target_arch = "wasm32")]
mod local_scan;
pub mod macd_events;
#[cfg(any(target_arch = "wasm32", test))]
mod fengyun;
mod main_marks;
pub mod msigm8;
#[cfg(target_arch = "wasm32")]
mod msigm8_overlay;
#[cfg(not(target_arch = "wasm32"))]
pub mod parameters;
#[cfg(target_arch = "wasm32")]
mod plan_analysis;
pub mod trend;
pub mod sixpulse;
#[cfg(target_arch = "wasm32")]
mod sixpulse_overlay;
#[cfg(target_arch = "wasm32")]
mod sixpulse_pane;
pub mod sixpulse_price;
pub mod swings;
pub mod tdx;

pub fn directed_efficiency(closes: &[Option<f64>], period: usize) -> Vec<Option<f64>> {
    let mut output = vec![None; closes.len()];
    if period == 0 || period >= closes.len() {
        return output;
    }
    for (i, window) in closes.windows(period + 1).enumerate() {
        let mut distance = 0.0;
        let mut prices = window.iter().map(|v| v.filter(|x| x.is_finite()));
        let Some(first) = prices.next().flatten() else {
            continue;
        };
        let mut last = first;
        for price in prices {
            let Some(price) = price else {
                distance = f64::NAN;
                break;
            };
            distance += (price - last).abs();
            last = price;
        }
        if distance.is_finite() {
            output[i + period] = Some(if distance == 0.0 {
                0.0
            } else {
                ((last - first) / distance).clamp(-1.0, 1.0)
            });
        }
    }
    output
}

#[cfg(test)]
#[test]
fn directed_efficiency_retains_sign_and_skips_missing_windows() {
    let prices = [
        Some(10.0),
        Some(11.0),
        Some(12.0),
        Some(11.0),
        Some(10.0),
        Some(10.0),
        Some(10.0),
        None,
        Some(11.0),
        Some(12.0),
        Some(13.0),
    ];
    assert_eq!(
        directed_efficiency(&prices, 2),
        vec![
            None,
            None,
            Some(1.0),
            Some(0.0),
            Some(-1.0),
            Some(-1.0),
            Some(0.0),
            None,
            None,
            None,
            Some(1.0),
        ]
    );
}

#[derive(Clone, Copy)]
pub enum EmaFormula {
    Weighted,
    Delta,
}

#[derive(Clone)]
struct Ema {
    last: Option<f64>,
    denominator: f64,
    alpha: f64,
    formula: EmaFormula,
}

impl Ema {
    fn new(period: f64, formula: EmaFormula) -> Self {
        let denominator = period + 1.0;
        Self {
            last: None,
            denominator,
            alpha: 2.0 / denominator,
            formula,
        }
    }

    fn update(&mut self, value: f64) -> f64 {
        let next = match (self.last, self.formula) {
            (None, _) => value,
            (Some(last), EmaFormula::Weighted) => self.alpha * value + (1.0 - self.alpha) * last,
            (Some(last), EmaFormula::Delta) => last + (value - last) * 2.0 / self.denominator,
        };
        self.last = Some(next);
        next
    }
}

pub fn ema(series: &mut [Option<f64>], period: f64, formula: EmaFormula) {
    let mut state = Ema::new(period, formula);
    for value in series.iter_mut().flatten() {
        *value = state.update(*value);
    }
}

pub fn macd(
    closes: impl Iterator<Item = Option<f64>>,
    fast: f64,
    slow: f64,
    signal: f64,
    formula: EmaFormula,
) -> Vec<[f64; 3]> {
    let mut fast = Ema::new(fast, formula);
    let mut slow = Ema::new(slow, formula);
    let mut signal = Ema::new(signal, formula);
    // Browser DIF and histogram operands use JS (v || 0). The scanner
    // accepts ordinary finite input prices and subtracts the EMA values directly.
    let operand = |v: f64| {
        if matches!(formula, EmaFormula::Delta) && (v == 0.0 || v.is_nan()) {
            0.0
        } else {
            v
        }
    };
    closes
        .map(|close| {
            let dif = close.map_or(0.0, |v| operand(fast.update(v)) - operand(slow.update(v)));
            let dea = signal.update(dif);
            [dif, dea, dif - operand(dea)]
        })
        .collect()
}

/// None denotes the V1 loss-free branch (an integer 100 in the scan API).
pub fn rsi(
    closes: impl Iterator<Item = f64>,
    period: f64,
    formula: EmaFormula,
) -> Vec<Option<f64>> {
    let mut previous = None;
    let mut gains = Ema::new(period, formula);
    let mut losses = Ema::new(period, formula);
    let browser = matches!(formula, EmaFormula::Delta);
    let positive = |v: f64| if v.is_nan() { v } else { v.max(0.0) };
    closes
        .map(|price| {
            let (up, down) = match previous.replace(price) {
                None => (0.0, 0.0),
                Some(prior) => (positive(price - prior), positive(prior - price)),
            };
            let gain = gains.update(up);
            let loss = losses.update(down);
            if loss == 0.0 || (browser && loss.is_nan()) {
                None
            } else {
                let gain = if browser && gain.is_nan() { 0.0 } else { gain };
                Some(100.0 - 100.0 / (1.0 + gain / loss))
            }
        })
        .collect()
}

pub fn rma(series: &mut [Option<f64>], period: usize) {
    let mut total = 0.0;
    let mut count = 0;
    let mut previous = None;
    for slot in series {
        previous = match (*slot, previous) {
            (None, _) => {
                total = 0.0;
                count = 0;
                None
            }
            (Some(value), Some(last)) => Some(last + (value - last) / period as f64),
            (Some(value), None) => {
                total += value;
                count += 1;
                (count >= period).then(|| total / period as f64)
            }
        };
        *slot = previous;
    }
}

#[derive(Clone, Copy)]
pub enum SumMode {
    Plain,
    Compensated,
    Browser,
}

pub fn window_average(window: &[Option<f64>], period: f64, mode: SumMode) -> Option<f64> {
    window_total(window.iter().copied(), mode).map(|total| total / period)
}

fn window_total(values: impl IntoIterator<Item = Option<f64>>, mode: SumMode) -> Option<f64> {
    let mut sum: f64 = 0.0;
    let mut correction: f64 = 0.0;
    for value in values {
        let mut value = value?;
        if matches!(mode, SumMode::Browser) && (value.is_nan() || value == 0.0) {
            value = 0.0; // JS reduce adds (value || 0).
        }
        let next = sum + value;
        if matches!(mode, SumMode::Compensated) {
            // CPython 3.12 adds the Neumaier correction after the whole window.
            correction += if sum.abs() >= value.abs() {
                (sum - next) + value
            } else {
                (value - next) + sum
            };
        }
        sum = next;
    }
    if correction != 0.0 && correction.is_finite() {
        sum += correction;
    }
    Some(sum)
}

/// Positive counts mark rising closes, negative counts mark falling closes.
pub fn nine_turn(closes: &[Option<f64>]) -> Vec<Option<i8>> {
    let mut counts = vec![None; closes.len()];
    let mut last: i8 = 0;
    for i in 4..closes.len() {
        let direction = match (closes[i], closes[i - 4]) {
            (Some(c), Some(p)) if c.is_finite() && p.is_finite() && c > p => 1,
            (Some(c), Some(p)) if c.is_finite() && p.is_finite() && c < p => -1,
            _ => 0,
        };
        last = if direction == last.signum() {
            last % 9 + direction
        } else {
            direction
        };
        counts[i] = (last != 0).then_some(last);
    }
    counts
}

/// The most recent tied extremum wins. Each index enters and leaves the deque once.
pub fn aroon(prices: &[Option<f64>], period: usize, high: bool) -> Vec<Option<f64>> {
    use std::collections::VecDeque;
    let mut candidates: VecDeque<(usize, f64)> = VecDeque::new();
    let mut output = vec![None; prices.len()];
    for (i, &price) in prices.iter().enumerate() {
        let value = price.unwrap_or(0.0);
        if candidates.front().is_some_and(|(j, _)| i - j > period) {
            candidates.pop_front();
        }
        let mut extreme = i;
        if !value.is_nan() {
            while candidates
                .back()
                .is_some_and(|(_, p)| if high { value >= *p } else { value <= *p })
            {
                candidates.pop_back();
            }
            candidates.push_back((i, value));
            extreme = candidates[0].0;
        }
        if i >= period {
            output[i] = Some((100 * (period - (i - extreme))) as f64 / period as f64);
        }
    }
    output
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use std::cell::RefCell;

    // Separate presence from value so null, signed zero and NaN survive the ABI.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        value: f64,
        present: f64,
    }
    thread_local! {
        static POINTS: RefCell<Vec<Point>> = const { RefCell::new(Vec::new()) };
    }

    thread_local! {
        static MACD: RefCell<Vec<[f64;3]>> = const { RefCell::new(Vec::new()) };
    }

    thread_local! {
        static BBI_PERIODS: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    }

    #[no_mangle]
    pub extern "C" fn nine_counts() -> *const f64 {
        POINTS.with_borrow(|points| {
            let closes: Vec<_> = points
                .iter()
                .map(|p| (p.present != 0.).then_some(p.value))
                .collect();
            let values = nine_turn(&closes);
            let lane = |sign: i8| {
                values
                    .iter()
                    .map(|value| match value {
                        Some(n) if n.signum() == sign => extra::Point::Number(n.abs() as f64),
                        _ => extra::Point::Gap,
                    })
                    .collect()
            };
            crate::extra_browser::pack(vec![
                extra::Line("上涨计数", lane(1)),
                extra::Line("下跌计数", lane(-1)),
            ])
        })
    }

    thread_local! {
        static NINE_LABELS: RefCell<Vec<[f64; 2]>> = const { RefCell::new(Vec::new()) };
    }

    // Only completed groups and a still-forming tail get chart labels. Keep
    // per-bar counts unchanged so earlier decisions never see future bars.
    #[no_mangle]
    pub extern "C" fn nine_labels() -> *const [f64; 2] {
        NINE_LABELS.with_borrow_mut(|labels| {
            labels.clear();
            POINTS.with_borrow(|points| {
                for (index, point) in points.iter().enumerate() {
                    let count = point.value;
                    if point.present != 0.
                        && (count == 9.
                            || (index + 1 == points.len() && (6. ..9.).contains(&count)))
                    {
                        for n in 1..=count as usize {
                            labels.push([index as f64 - count + n as f64, n as f64]);
                        }
                    }
                }
            });
            labels.as_ptr()
        })
    }

    #[no_mangle]
    pub extern "C" fn nine_labels_len() -> usize {
        NINE_LABELS.with_borrow(Vec::len)
    }

    #[no_mangle]
    pub extern "C" fn bbi_periods(n: usize) -> *mut f64 {
        BBI_PERIODS.with_borrow_mut(|p| {
            p.resize(n, 1.);
            p.as_mut_ptr()
        })
    }

    #[no_mangle]
    pub extern "C" fn bbi() -> *const f64 {
        POINTS.with_borrow(|points| {
            BBI_PERIODS.with_borrow(|periods| {
                let closes: Vec<_> = points
                    .iter()
                    .map(|p| (p.present != 0.).then_some(p.value))
                    .collect();
                let values = crate::averages::bbi(&closes, periods, SumMode::Browser);
                crate::extra_browser::pack(vec![extra::Line(
                    "main",
                    values.into_iter().map(extra::Point::from).collect(),
                )])
            })
        })
    }

    #[no_mangle]
    pub extern "C" fn calculate_macd(fast: f64, slow: f64, signal: f64) -> *const f64 {
        POINTS.with_borrow(|points| {
            MACD.with_borrow_mut(|output| {
                *output = macd(
                    points.iter().map(|p| (p.present != 0.0).then_some(p.value)),
                    fast,
                    slow,
                    signal,
                    EmaFormula::Delta,
                );
                output.as_ptr().cast()
            })
        })
    }

    #[no_mangle]
    pub extern "C" fn calculate_bollinger(period: f64, scale: f64) -> *const f64 {
        POINTS.with_borrow(|points| {
            let closes: Vec<_> = points
                .iter()
                .map(|p| (p.present != 0.0).then_some(p.value))
                .collect();
            let lines = bollinger::calculate(&closes, period, scale, SumMode::Browser, |v| v * v)
                .expect("browser variance accepts all quote values");
            crate::extra_browser::pack(lines)
        })
    }

    #[no_mangle]
    pub extern "C" fn reserve_points(count: usize) -> *mut f64 {
        POINTS.with_borrow_mut(|points| {
            points.resize(count, Point::default());
            points.as_mut_ptr().cast()
        })
    }

    #[no_mangle]
    pub extern "C" fn calculate(operation: u32, period: f64) {
        POINTS.with_borrow_mut(|points| {
            let mut values: Vec<_> = points
                .iter()
                .map(|p| (p.present != 0.0).then_some(p.value))
                .collect();
            match operation {
                0 => ema(&mut values, period, EmaFormula::Delta),
                1 => rma(&mut values, period as usize),
                2 => {
                    // Reverse traversal keeps the original inputs available for each window.
                    for i in (0..values.len()).rev() {
                        values[i] = if i as f64 >= period - 1.0 {
                            let start = (i as f64 - period + 1.0) as usize;
                            window_average(&values[start..=i], period, SumMode::Browser)
                        } else {
                            None
                        };
                    }
                }
                3 => {
                    values = nine_turn(&values)
                        .into_iter()
                        .map(|n| n.map(f64::from))
                        .collect()
                }
                4 | 5 => values = aroon(&values, period as usize, operation == 4),
                6 => {
                    values = rsi(
                        values.iter().map(|v| v.unwrap_or(0.0)),
                        period,
                        EmaFormula::Delta,
                    )
                    .into_iter()
                    .map(|value| Some(value.unwrap_or(100.0)))
                    .collect();
                }
                7 => values = crate::extra::rolling_sum(&values, period as usize),
                8 => values = crate::extra::average(&values, period as usize),
                9 | 10 if period >= 1.0 => {
                    let prices: Vec<_> = points.iter().map(|point| point.value).collect();
                    values = crate::extra::extreme(&prices, period as usize, operation == 9);
                }
                9 | 10 => values.fill(None),
                // Only the chart and crosshair display twice the MACD difference.
                // The scanner, structure detection and near-cross use raw values.
                11 => values.iter_mut().flatten().for_each(|v| *v *= 2.),
                12 => values = super::directed_efficiency(&values, period as usize),
                _ => unreachable!(),
            }
            for (p, value) in points.iter_mut().zip(values) {
                p.value = value.unwrap_or_default();
                p.present = if value.is_some() { 1.0 } else { 0.0 };
            }
        })
    }
}
