//! Chart and scanner formulas seeded from the first observation or first complete window.
use crate::extra::{average, extreme, rolling_sum, Bar, Line, Point};
use crate::{ema, rma, window_total, EmaFormula, SumMode};
type Series = Vec<Option<f64>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Indicator {
    Expma,
    Dema,
    Tema,
    Trix,
    Ppo,
    Hma,
    Kc,
    Supertrend,
    Sar,
    Kdj,
    KdjCandle,
    StochRsi,
    Mfi,
    Ao,
    Bias,
    Pvt,
    Bop,
    Adl,
    Cho,
    Bbw,
    Bbp,
}
impl Indicator {
    pub const ALL: [(&'static str, Self); 21] = [
        ("EXPMA", Self::Expma),
        ("DEMA", Self::Dema),
        ("TEMA", Self::Tema),
        ("TRIX", Self::Trix),
        ("PPO", Self::Ppo),
        ("HMA", Self::Hma),
        ("KC", Self::Kc),
        ("SUPERTREND", Self::Supertrend),
        ("SAR", Self::Sar),
        ("KDJ", Self::Kdj),
        ("KDJ_CANDLE", Self::KdjCandle),
        ("STOCHRSI", Self::StochRsi),
        ("MFI", Self::Mfi),
        ("AO", Self::Ao),
        ("BIAS", Self::Bias),
        ("PVT", Self::Pvt),
        ("BOP", Self::Bop),
        ("ADL", Self::Adl),
        ("CHO", Self::Cho),
        ("BBW", Self::Bbw),
        ("BBP", Self::Bbp),
    ];
    pub fn volume(self) -> bool {
        matches!(self, Self::Mfi | Self::Pvt | Self::Adl | Self::Cho)
    }
}

#[derive(Default, Clone, Copy)]
pub struct Params {
    pub period: usize,
    pub fast: usize,
    pub slow: usize,
    pub signal: usize,
    pub k: usize,
    pub d: usize,
    pub rsi: usize,
    pub atr: usize,
    pub multiplier: f64,
    pub scale: f64,
    pub start: f64,
    pub increment: f64,
    pub maximum: f64,
}
impl Params {
    pub fn from_fields(p: [f64; 13]) -> Option<Self> {
        if p[..8]
            .iter()
            .any(|v| !(1. ..=2000.).contains(v) || v.fract() != 0.)
        {
            return None;
        }
        Some(Self {
            period: p[0] as _,
            fast: p[1] as _,
            slow: p[2] as _,
            signal: p[3] as _,
            k: p[4] as _,
            d: p[5] as _,
            rsi: p[6] as _,
            atr: p[7] as _,
            multiplier: p[8],
            scale: p[9],
            start: p[10],
            increment: p[11],
            maximum: p[12],
        })
    }
}
fn line(name: &'static str, values: impl IntoIterator<Item = Option<f64>>) -> Line {
    Line(name, values.into_iter().map(Point::from).collect())
}
fn smooth(values: &[Option<f64>], n: usize) -> Series {
    let mut out = values.to_vec();
    ema(&mut out, n as f64, EmaFormula::Delta);
    out
}
fn combine(a: &[Option<f64>], b: &[Option<f64>], f: impl Fn(f64, f64) -> f64) -> Series {
    a.iter().zip(b).map(|(&x, &y)| Some(f(x?, y?))).collect()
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
fn truth(v: f64) -> bool {
    v != 0. && !v.is_nan()
}

fn wma(values: &[Option<f64>], n: usize) -> Series {
    let (mut total, mut weighted, mut valid) = (0., 0., 0usize);
    values
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            let incoming = x.unwrap_or(0.);
            weighted += (i + 1).min(n) as f64 * incoming;
            let previous = if i >= n {
                weighted -= total;
                values[i - n]
            } else {
                None
            };
            total += incoming - previous.unwrap_or(0.);
            valid = valid + usize::from(x.is_some()) - usize::from(previous.is_some());
            (valid == n).then(|| weighted / ((n * (n + 1)) as f64 / 2.))
        })
        .collect()
}

fn true_range(bars: &[Bar], n: usize) -> Series {
    let mut values: Series = bars
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let range = b.high - b.low;
            Some(if i == 0 {
                range
            } else {
                js_max(
                    js_max(range, (b.high - bars[i - 1].close).abs()),
                    (b.low - bars[i - 1].close).abs(),
                )
            })
        })
        .collect();
    rma(&mut values, n);
    values
}

fn trend(bars: &[Bar], atr: Series, multiplier: f64) -> Vec<Line> {
    let (mut upper, mut lower, mut up, mut ready) = (0., 0., false, false);
    let mut main = Vec::new();
    let mut direction = Vec::new();
    for (i, (b, a)) in bars.iter().zip(atr).enumerate() {
        if let Some(a) = a {
            let mid = (b.high + b.low) / 2.;
            let (bu, bl) = (mid + multiplier * a, mid - multiplier * a);
            if ready {
                if bu < upper || bars[i - 1].close > upper {
                    upper = bu
                }
                if bl > lower || bars[i - 1].close < lower {
                    lower = bl
                }
                up = if up {
                    !(b.close < lower)
                } else {
                    b.close > upper
                };
            } else {
                upper = bu;
                lower = bl;
                ready = true;
            }
            main.push(Point::Number(if up { lower } else { upper }));
            direction.push(Point::Integer(if up { 1 } else { -1 }));
        } else {
            main.push(Point::Gap);
            direction.push(Point::Gap)
        }
    }
    vec![Line("main", main), Line("direction", direction)]
}

fn sar(bars: &[Bar], p: Params) -> Line {
    let mut out = vec![Point::Gap; bars.len()];
    if bars.len() >= 2 {
        let mut up = bars[1].close > bars[0].close;
        let mut value = if up { bars[0].low } else { bars[0].high };
        let mut ep = if up { bars[1].high } else { bars[1].low };
        let mut accel = p.start;
        out[1] = Point::Number(value);
        for i in 2..bars.len() {
            let b = bars[i];
            value += accel * (ep - value);
            if if up { value > b.low } else { value < b.high } {
                value = if up {
                    js_max(ep, b.high)
                } else {
                    js_min(ep, b.low)
                };
                up = !up;
                ep = if up { b.high } else { b.low };
                accel = p.start;
            } else {
                value = if up {
                    js_min(js_min(value, bars[i - 1].low), bars[i - 2].low)
                } else {
                    js_max(js_max(value, bars[i - 1].high), bars[i - 2].high)
                };
                if if up { b.high > ep } else { b.low < ep } {
                    ep = if up { b.high } else { b.low };
                    accel = js_min(p.maximum, accel + p.increment);
                }
            }
            out[i] = Point::Number(value);
        }
    }
    Line("main", out)
}

fn kdj(bars: &[Bar], p: Params, candles: bool) -> Vec<Line> {
    let hi = extreme(
        &bars.iter().map(|b| b.high).collect::<Vec<_>>(),
        p.period,
        true,
    );
    let lo = extreme(
        &bars.iter().map(|b| b.low).collect::<Vec<_>>(),
        p.period,
        false,
    );
    let (mut k, mut d) = (50., 50.);
    let (mut low_run, mut high_run) = (0, 0);
    let mut prior = None;
    let mut lines = if candles {
        ["低位金叉", "高位死叉", "连续极值"]
    } else {
        ["k", "d", "j"]
    }
    .map(|name| Line(name, Vec::new()));
    for ((bar, hi), lo) in bars.iter().zip(hi).zip(lo) {
        let points = if let (Some(hi), Some(lo)) = (hi, lo) {
            let raw = if hi == lo {
                50.
            } else {
                100. * (bar.close - lo) / (hi - lo)
            };
            k += (raw - k) / p.k as f64;
            d += (k - d) / p.d as f64;
            if candles {
                low_run = if js_max(k, d) <= 25. { low_run + 1 } else { 0 };
                high_run = if js_min(k, d) >= 75. { high_run + 1 } else { 0 };
                let (mut golden, mut dead) = (false, false);
                if let Some((before, pd)) = prior {
                    let after = k - d;
                    if before <= 0. && after > 0. || before >= 0. && after < 0. {
                        let height = pd + (before / (before - after)) * (d - pd);
                        golden = after > 0. && height <= 25.;
                        dead = after < 0. && height >= 75.;
                    }
                }
                prior = Some((k - d, d));
                [golden, dead, !golden && !dead && low_run.max(high_run) >= 3].map(|v| {
                    if v {
                        Point::Integer(1)
                    } else {
                        Point::Gap
                    }
                })
            } else {
                [k, d, 3. * k - 2. * d].map(Point::Number)
            }
        } else {
            [Point::Gap; 3]
        };
        for (l, v) in lines.iter_mut().zip(points) {
            l.1.push(v)
        }
    }
    Vec::from(lines)
}

fn stoch_rsi(bars: &[Bar], p: Params) -> Vec<Line> {
    let mut gain = Vec::with_capacity(bars.len());
    let mut loss = Vec::with_capacity(bars.len());
    for (i, b) in bars.iter().enumerate() {
        gain.push((i > 0).then(|| js_max(0., b.close - bars[i - 1].close)));
        loss.push((i > 0).then(|| js_max(0., bars[i - 1].close - b.close)));
    }
    rma(&mut gain, p.rsi);
    rma(&mut loss, p.rsi);
    let rsi = combine(&gain, &loss, |g, l| {
        if !truth(g) && !truth(l) {
            50.
        } else if !truth(l) {
            100.
        } else {
            100. - 100. / (1. + g / l)
        }
    });
    let raw: Series = rsi
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            if i < p.rsi + p.period - 1 {
                return None;
            }
            let window = &rsi[i + 1 - p.period..=i];
            let hi = window
                .iter()
                .flatten()
                .copied()
                .fold(f64::NEG_INFINITY, js_max);
            let lo = window.iter().flatten().copied().fold(f64::INFINITY, js_min);
            if hi == lo {
                None
            } else {
                Some(100. * (v? - lo) / (hi - lo))
            }
        })
        .collect();
    let k = average(&raw, p.k);
    let d = average(&k, p.d);
    vec![line("k", k), line("d", d)]
}

pub fn calculate(
    bars: &[Bar],
    opens: &[f64],
    indicator: Indicator,
    p: Params,
    mode: SumMode,
    square: impl Fn(f64) -> f64,
) -> Option<Vec<Line>> {
    use Indicator::*;
    if indicator == Bop && opens.len() != bars.len() {
        return None;
    }
    let c: Series = bars.iter().map(|b| Some(b.close)).collect();
    let n = p.period;
    let result = match indicator {
        Expma => vec![
            line("fast", smooth(&c, p.fast)),
            line("slow", smooth(&c, p.slow)),
        ],
        Dema | Tema | Trix => {
            let a = smooth(&c, n);
            let b = smooth(&a, n);
            if indicator == Dema {
                vec![line("main", combine(&a, &b, |x, y| 2. * x - y))]
            } else {
                let triple = smooth(&b, n);
                if indicator == Tema {
                    vec![line(
                        "main",
                        (0..c.len()).map(|i| Some(3. * a[i]? - 3. * b[i]? + triple[i]?)),
                    )]
                } else {
                    let main: Series = (0..c.len())
                        .map(|i| {
                            if i == 0 || !truth(triple[i - 1]?) {
                                return None;
                            }
                            Some(100. * (triple[i]? - triple[i - 1]?) / triple[i - 1]?)
                        })
                        .collect();
                    let signal = smooth(&main, p.signal);
                    vec![line("main", main), line("signal", signal)]
                }
            }
        }
        Ppo => {
            let fast = smooth(&c, p.fast);
            let slow = smooth(&c, p.slow);
            let main: Series = fast
                .iter()
                .zip(slow)
                .map(|(&x, y)| {
                    let y = y?;
                    if truth(y) {
                        Some(100. * (x? - y) / y)
                    } else {
                        None
                    }
                })
                .collect();
            let signal = smooth(&main, p.signal);
            let hist = combine(&main, &signal, |x, y| x - y);
            vec![
                line("main", main),
                line("signal", signal),
                line("hist", hist),
            ]
        }
        Hma => {
            let full = wma(&c, n);
            let half = wma(&c, (n / 2).max(1));
            vec![line(
                "main",
                wma(
                    &combine(&half, &full, |h, f| 2. * h - f),
                    (n as f64).sqrt().round() as usize,
                ),
            )]
        }
        Kc => {
            let mid = smooth(&c, n);
            let a = true_range(bars, p.atr);
            let upper = combine(&mid, &a, |x, y| x + p.multiplier * y);
            let lower = combine(&mid, &a, |x, y| x - p.multiplier * y);
            vec![line("mid", mid), line("upper", upper), line("lower", lower)]
        }
        Supertrend => trend(bars, true_range(bars, n), p.multiplier),
        Sar => vec![sar(bars, p)],
        Kdj | KdjCandle => kdj(bars, p, indicator == KdjCandle),
        StochRsi => stoch_rsi(bars, p),
        Mfi => {
            let mut pos = Vec::new();
            let mut neg = Vec::new();
            let mut prior = None;
            for b in bars {
                let x = (b.high + b.low + b.close) / 3.;
                pos.push(prior.map(|prev| if x > prev { x * b.volume } else { 0. }));
                neg.push(prior.map(|prev| if x < prev { x * b.volume } else { 0. }));
                prior = Some(x);
            }
            vec![Line(
                "main",
                rolling_sum(&pos, n)
                    .into_iter()
                    .zip(rolling_sum(&neg, n))
                    .map(|(x, y)| match (x, y) {
                        (Some(a), Some(b)) if truth(a) || truth(b) => {
                            if !truth(b) {
                                Point::Integer(100)
                            } else {
                                Point::Number(100. - 100. / (1. + a / b))
                            }
                        }
                        _ => Point::Gap,
                    })
                    .collect(),
            )]
        }
        Ao => {
            let median: Series = bars.iter().map(|b| Some((b.high + b.low) / 2.)).collect();
            vec![line(
                "hist",
                combine(
                    &average(&median, p.fast),
                    &average(&median, p.slow),
                    |a, b| a - b,
                ),
            )]
        }
        Bias => vec![line(
            "main",
            average(&c, n).into_iter().zip(bars).map(|(mean, b)| {
                let ma = mean?;
                truth(ma).then(|| 100. * (b.close - ma) / ma)
            }),
        )],
        Pvt => {
            let mut total = 0.;
            vec![Line(
                "main",
                bars.iter()
                    .enumerate()
                    .map(|(i, b)| {
                        if i == 0 {
                            return Point::Integer(0);
                        }
                        let prior = bars[i - 1].close;
                        if !truth(prior) {
                            return Point::Gap;
                        }
                        total += (b.close - prior) / prior * b.volume;
                        Point::Number(total)
                    })
                    .collect(),
            )]
        }
        Bop => vec![Line(
            "main",
            bars.iter()
                .zip(opens)
                .map(|(b, o)| {
                    if b.high == b.low {
                        Point::Integer(0)
                    } else {
                        Point::Number((b.close - o) / (b.high - b.low))
                    }
                })
                .collect(),
        )],
        Adl | Cho => {
            let mut total = 0.;
            let mut leading_flat = true;
            let mut ad = Vec::new();
            let mut points = Vec::new();
            for b in bars {
                if b.high != b.low {
                    total += (2. * b.close - b.high - b.low) / (b.high - b.low) * b.volume;
                    leading_flat = false;
                } else {
                    total += 0.;
                }
                ad.push(Some(total));
                points.push(if leading_flat {
                    Point::Integer(0)
                } else {
                    Point::Number(total)
                });
            }
            if indicator == Adl {
                vec![Line("main", points)]
            } else {
                let mut result = line(
                    "main",
                    combine(&smooth(&ad, p.fast), &smooth(&ad, p.slow), |x, y| x - y),
                );
                if matches!(points.first(), Some(Point::Integer(0))) {
                    result.1[0] = Point::Integer(0)
                }
                vec![result]
            }
        }
        Bbw | Bbp => {
            let mut points = Vec::new();
            for (i, mean) in average(&c, n).into_iter().enumerate() {
                let Some(mid) = mean else {
                    points.push(Point::Gap);
                    continue;
                };
                let squares = c[i + 1 - n..=i]
                    .iter()
                    .map(|v| Some(square(v.unwrap() - mid)));
                let sum = window_total(
                    squares,
                    if matches!(mode, SumMode::Browser) {
                        SumMode::Plain
                    } else {
                        mode
                    },
                )?;
                if !matches!(mode, SumMode::Browser) && !sum.is_finite() {
                    return None;
                }
                let sd = (sum / n as f64).sqrt();
                let span = 2. * p.scale * sd;
                let x = bars[i].close;
                let value = if indicator == Bbw {
                    truth(mid).then(|| span / mid * 100.)
                } else if sd <= f64::EPSILON * js_max(js_max(1., x.abs()), mid.abs()) * 8. {
                    None
                } else {
                    Some((x - mid + span / 2.) / span)
                };
                points.push(value.into());
            }
            vec![Line("main", points)]
        }
    };
    Some(result)
}
