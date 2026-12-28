//! Intrabar plan estimates. A trial changes only the most recent candle.
use crate::{Ema, EmaFormula};
use std::cell::RefCell;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Candle {
    time: f64,
    close: f64,
    high: f64,
    low: f64,
    volume: f64,
    reset_vwap: f64,
}

thread_local! {
    static BARS: RefCell<Vec<Candle>> = const { RefCell::new(Vec::new()) };
    static PERIODS: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    static RESULT: RefCell<[f64; 12]> = const { RefCell::new([0.; 12]) };
}

#[link(wasm_import_module = "plan")]
extern "C" {
    // Decimal rounding has the same ECMAScript semantics as displayed market ticks.
    fn precision14(price: f64) -> f64;
}

#[no_mangle]
pub extern "C" fn plan_bars(n: usize) -> *mut Candle {
    BARS.with_borrow_mut(|v| {
        v.resize(n, Candle::default());
        v.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn plan_periods(n: usize) -> *mut f64 {
    PERIODS.with_borrow_mut(|v| {
        v.resize(n, 0.);
        v.as_mut_ptr()
    })
}

fn output(values: &[f64]) -> *const f64 {
    RESULT.with_borrow_mut(|r| {
        r[..values.len()].copy_from_slice(values);
        r.as_ptr()
    })
}

fn js_zero(value: f64) -> f64 {
    if value == 0. || value.is_nan() {
        0.
    } else {
        value
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
fn js_min(a: f64, b: f64) -> f64 {
    -js_max(-a, -b)
}

struct Window<'a> {
    prior: &'a [Candle],
    sum: f64,
    period: f64,
}
impl<'a> Window<'a> {
    fn new(history: &'a [Candle], period: f64) -> Option<Self> {
        let i = history.len() as f64;
        if !(i >= period - 1.) {
            return None;
        }
        let prior = history.get((i - period + 1.) as usize..)?;
        let sum = prior.iter().fold(0., |s, b| s + js_zero(b.close));
        Some(Self { prior, sum, period })
    }
    fn mean(&self, price: f64) -> f64 {
        (self.sum + js_zero(price)) / self.period
    }
}

enum Formula<'a> {
    Price,
    Mean(Window<'a>),
    Ema(Ema),
    Bbi(Vec<Window<'a>>),
    Band(Window<'a>, f64),
    Macd {
        fast: Ema,
        slow: Ema,
        signal: Ema,
    },
    Rsi {
        prior: Option<f64>,
        gain: Ema,
        loss: Ema,
    },
    Vwap {
        pv: f64,
        vol: f64,
        bar: Candle,
    },
}

fn averages(period: f64) -> Ema {
    Ema::new(period, EmaFormula::Delta)
}

impl<'a> Formula<'a> {
    fn prepare(kind: u32, bars: &'a [Candle], periods: &[f64], scale: f64) -> Option<Self> {
        let (&bar, history) = bars.split_last()?;
        let first = periods.first().copied().unwrap_or(14.);
        Some(match kind {
            0 => Self::Price,
            1 | 4 => Self::Mean(Window::new(history, first)?),
            2 => {
                let mut ema = averages(first);
                for b in history {
                    ema.update(b.close);
                }
                Self::Ema(ema)
            }
            3 => Self::Bbi(
                periods
                    .iter()
                    .map(|&p| Window::new(history, p))
                    .collect::<Option<_>>()?,
            ),
            5 | 6 => Self::Band(
                Window::new(history, first)?,
                if kind == 5 { scale } else { -scale },
            ),
            7 => {
                let mut fast = averages(first);
                let mut slow = averages(*periods.get(1)?);
                let mut signal = averages(*periods.get(2)?);
                for b in history {
                    signal.update(js_zero(fast.update(b.close)) - js_zero(slow.update(b.close)));
                }
                Self::Macd { fast, slow, signal }
            }
            8 => {
                let mut gain = averages(first);
                let mut loss = averages(first);
                let mut prior = None;
                for b in history {
                    gain.update(prior.map_or(0., |p| js_max(0., b.close - p)));
                    loss.update(prior.map_or(0., |p| js_max(0., p - b.close)));
                    prior = Some(b.close);
                }
                Self::Rsi { prior, gain, loss }
            }
            9 => {
                let mut pv = 0.;
                let mut vol = 0.;
                if bar.reset_vwap == 0. {
                    for b in &history[history
                        .iter()
                        .rposition(|b| b.reset_vwap != 0.)
                        .unwrap_or(0)..]
                    {
                        pv += (b.high + b.low + b.close) / 3. * b.volume;
                        vol += b.volume;
                    }
                }
                Self::Vwap { pv, vol, bar }
            }
            _ => return None,
        })
    }

    // Return the displayed indicator and signed distance to the decision boundary.
    fn trial(&self, price: f64, threshold: f64) -> Option<(f64, f64)> {
        let value = match self {
            Self::Price => return Some((price, price - threshold)),
            Self::Mean(w) => w.mean(price),
            Self::Ema(prev) => prev.clone().update(price),
            Self::Bbi(windows) => {
                windows
                    .iter()
                    .fold(0., |sum, w| sum + js_zero(w.mean(price)))
                    / windows.len() as f64
            }
            Self::Band(w, scale) => {
                let mid = js_zero(w.mean(price));
                let squares = w.prior.iter().fold(0., |sum, b| {
                    let d = b.close - mid;
                    sum + d * d
                });
                let d = price - mid;
                mid + scale * ((squares + d * d) / w.period).sqrt()
            }
            Self::Macd { fast, slow, signal } => {
                let dif = js_zero(fast.clone().update(price)) - js_zero(slow.clone().update(price));
                let dea = signal.clone().update(dif);
                return (dif.is_finite() && dea.is_finite()).then_some((dif, dif - dea));
            }
            Self::Rsi { prior, gain, loss } => {
                let g = gain
                    .clone()
                    .update(prior.map_or(0., |p| js_max(0., price - p)));
                let l = loss
                    .clone()
                    .update(prior.map_or(0., |p| js_max(0., p - price)));
                let value = if js_zero(l) == 0. {
                    100.
                } else {
                    100. - 100. / (1. + js_zero(g) / l)
                };
                return value.is_finite().then_some((value, value - threshold));
            }
            Self::Vwap { pv, vol, bar } => {
                let (high, low) = if price == bar.close {
                    (bar.high, bar.low)
                } else {
                    (js_max(bar.high, price), js_min(bar.low, price))
                };
                (pv + (high + low + price) / 3. * bar.volume) / (vol + bar.volume)
            }
        };
        value.is_finite().then_some((value, price - value))
    }
}

fn sign(v: f64) -> f64 {
    if v == 0. || v.is_nan() {
        v
    } else {
        v.signum()
    }
}

fn estimate(
    formula: &Formula,
    bar: Candle,
    tick: f64,
    threshold: f64,
    above: bool,
) -> Option<[f64; 3]> {
    let (value, current) = formula.trial(bar.close, threshold)?;
    let measure = |price| formula.trial(price, threshold).map(|(_, margin)| margin);
    let matches = |m: f64| if above { m >= 0. } else { m <= 0. };
    let mut low = tick;
    let mut high = js_max(js_max(bar.close * 2., bar.high * 2.), tick * 2.);
    let mut left = measure(low)?;
    let mut right = Some(measure(high)?);
    for _ in 0..8 {
        if !right.is_some_and(|r| sign(left) == sign(r)) {
            break;
        }
        high *= 2.;
        right = measure(high);
    }
    let mut boundary = f64::NAN;
    if right.is_some_and(|r| left != r && sign(left) != sign(r)) {
        for _ in 0..64 {
            if !(high - low > tick / 1000.) {
                break;
            }
            let middle = (low + high) / 2.;
            let Some(margin) = measure(middle) else { break };
            if sign(margin) == sign(left) {
                low = middle;
                left = margin;
            } else {
                high = middle;
            }
        }
        let index = ((low + high) / 2. / tick).floor();
        for i in [index - 1., index, index + 1., index + 2.] {
            if !(i > 0.) {
                continue;
            }
            let candidate = unsafe { precision14(i * tick) };
            if !measure(candidate).is_some_and(matches) {
                continue;
            }
            if [-tick, tick].iter().any(|offset| {
                let neighbor = unsafe { precision14(candidate + offset) };
                neighbor > 0. && measure(neighbor).is_some_and(|m| !matches(m))
            }) {
                boundary = candidate;
                break;
            }
        }
    }
    Some([boundary, value, f64::from(matches(current))])
}

#[no_mangle]
pub extern "C" fn plan_estimate(
    kind: u32,
    scale: f64,
    tick: f64,
    threshold: f64,
    above: bool,
) -> *const f64 {
    BARS.with_borrow(|bars| {
        PERIODS.with_borrow(|periods| {
            let result = Formula::prepare(kind, bars, periods, scale)
                .and_then(|formula| estimate(&formula, *bars.last()?, tick, threshold, above));
            result.map_or(std::ptr::null(), |r| output(&r))
        })
    })
}

#[no_mangle]
pub extern "C" fn plan_trend(t1: f64, p1: f64, t2: f64, p2: f64, above: bool) -> *const f64 {
    BARS.with_borrow(|bars| {
        let n = bars.len();
        if n < 2 || t1 < bars[0].time || t2 > bars[n - 2].time {
            return output(&[0., 0., 0.]);
        }
        let times = bars.iter().map(|b| b.time).collect::<Vec<_>>();
        let Some(line) = crate::trend::Trend::project(&times, [t1, p1, t2, p2]) else {
            return output(&[0., 0., 0.]);
        };
        let (Some(prev), Some(price)) = (line.at(n - 2), line.at(n - 1)) else {
            return output(&[1., 0., 0.]);
        };
        let met = if above {
            bars[n - 2].close <= prev && bars[n - 1].close > price
        } else {
            bars[n - 2].close >= prev && bars[n - 1].close < price
        };
        output(&[2., price, f64::from(met)])
    })
}

#[no_mangle]
pub extern "C" fn plan_structure() -> *const f64 {
    BARS.with_borrow(|bars| {
        let end = bars.len().saturating_sub(1);
        let history = &bars[end.saturating_sub(60)..end];
        let mut values = [f64::NAN; 8];
        for side in 0..2 {
            for (i, w) in history.windows(5).enumerate().rev() {
                let pivot = w[2];
                if [w[0], w[1], w[3], w[4]].iter().all(|b| {
                    if side == 0 {
                        b.high < pivot.high
                    } else {
                        b.low > pivot.low
                    }
                }) {
                    values[side * 2] = if side == 0 { pivot.high } else { pivot.low };
                    values[side * 2 + 1] = (end - history.len() + i + 2) as f64;
                    break;
                }
            }
        }
        for (i, w) in history.windows(12).enumerate().rev() {
            let upper = w.iter().fold(f64::NEG_INFINITY, |v, b| js_max(v, b.high));
            let lower = w.iter().fold(f64::INFINITY, |v, b| js_min(v, b.low));
            let width = upper - lower;
            if lower <= 0. || width <= 0. || width / lower > 0.08 {
                continue;
            }
            let visits = |edge: bool| {
                let mut previous = false;
                w.iter()
                    .filter(|b| {
                        let hit = if edge {
                            b.high >= upper - width * 0.2
                        } else {
                            b.low <= lower + width * 0.2
                        };
                        let visit = hit && !previous;
                        previous = hit;
                        visit
                    })
                    .count()
            };
            if visits(true) >= 2 && visits(false) >= 2 {
                let idx = (end - history.len() + i + 11) as f64;
                values[4..].copy_from_slice(&[upper, idx, lower, idx]);
                break;
            }
        }
        output(&values)
    })
}

#[no_mangle]
pub extern "C" fn plan_risk(
    entry: f64,
    defense: f64,
    qty: f64,
    budget: f64,
    present: u32,
) -> *const f64 {
    let valid = present & 3 == 3 && entry > defense;
    let share = entry - defense;
    let loss = share * qty;
    output(&[
        f64::from(valid),
        share,
        f64::from(valid && present & 4 != 0),
        loss,
        100. * share / entry,
        f64::from(valid && present & 12 == 12 && loss > budget),
    ])
}

// Values for the chart tool and the plan summary. Round each price once,
// keep six decimal places and use wide integer products for amounts.
#[no_mangle]
pub extern "C" fn reward_risk(
    entry: f64,
    stop: f64,
    target: f64,
    qty: f64,
    budget: f64,
    short: bool,
) -> *const f64 {
    const SCALE: f64 = 1_000_000.;
    let fixed = |v: f64| (v * SCALE).round() as i128;
    if ![entry, stop, target]
        .iter()
        .all(|v| v.is_finite() && *v > 0. && *v <= 1e10)
    {
        return std::ptr::null();
    }
    let direction = if short { -1 } else { 1 };
    let risk = (fixed(entry) - fixed(stop)) * direction;
    let gain = (fixed(target) - fixed(entry)) * direction;
    if risk <= 0 || gain <= 0 || fixed(stop) == 0 || fixed(target) == 0 {
        return std::ptr::null();
    }
    let amount = |delta: i128| {
        if qty > 0. && qty <= 1e10 {
            (delta * fixed(qty)) as f64 / (SCALE * SCALE)
        } else {
            f64::NAN
        }
    };
    let shares = if budget > 0. && budget <= 1e12 {
        (fixed(budget) / risk) as f64
    } else {
        f64::NAN
    };
    output(&[
        gain as f64 / risk as f64,
        amount(risk),
        amount(gain),
        shares,
    ])
}
