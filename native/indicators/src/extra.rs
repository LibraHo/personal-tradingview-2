//! Additional rolling OHLCV indicators. Input bars are in observation order.
use super::{window_total, SumMode};
use std::collections::VecDeque;

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Bar {
    pub close: f64,
    pub high: f64,
    pub low: f64,
    pub volume: f64,
}

#[derive(Clone, Copy)]
pub enum Point {
    Gap,
    Number(f64),
    Integer(i32),
}

impl From<Option<f64>> for Point {
    fn from(v: Option<f64>) -> Self {
        v.map_or(Self::Gap, Self::Number)
    }
}

pub struct Line(pub &'static str, pub Vec<Point>);

fn line(name: &'static str, values: impl IntoIterator<Item = Option<f64>>) -> Line {
    Line(name, values.into_iter().map(Point::from).collect())
}

pub fn rolling_sum(values: &[Option<f64>], n: usize) -> Vec<Option<f64>> {
    let (mut total, mut count) = (0.0, 0);
    (0..values.len())
        .map(|i| {
            if let Some(value) = values[i] {
                total += value;
                count += 1;
            }
            if i >= n {
                if let Some(value) = values[i - n] {
                    total -= value;
                    count -= 1;
                }
            }
            (count == n).then_some(total)
        })
        .collect()
}

pub(super) fn average(values: &[Option<f64>], n: usize) -> Vec<Option<f64>> {
    rolling_sum(values, n)
        .into_iter()
        .map(|x| x.map(|v| v / n as f64))
        .collect()
}

pub fn extreme(values: &[f64], n: usize, high: bool) -> Vec<Option<f64>> {
    let mut q = VecDeque::<usize>::new();
    values
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            while q
                .back()
                .is_some_and(|&j| if high { values[j] <= v } else { values[j] >= v })
            {
                q.pop_back();
            }
            q.push_back(i);
            if i - q[0] >= n {
                q.pop_front();
            }
            (i + 1 >= n).then(|| values[q[0]])
        })
        .collect()
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq)]
pub enum Indicator {
    Wma,
    Vwma,
    Dc,
    Stoch,
    Cci,
    Wr,
    Roc,
    Mom,
    Obv,
    Cmf,
    Vortex,
}

impl Indicator {
    pub fn default_period(self) -> usize {
        match self {
            Self::Stoch | Self::Wr | Self::Obv | Self::Vortex => 14,
            Self::Roc => 9,
            Self::Mom => 10,
            Self::Wma | Self::Vwma | Self::Dc | Self::Cci | Self::Cmf => 20,
        }
    }

    pub const SMOOTHING: usize = 3;

    pub const ALL: [(&'static str, Self); 11] = [
        ("WMA", Self::Wma),
        ("VWMA", Self::Vwma),
        ("DC", Self::Dc),
        ("STOCH", Self::Stoch),
        ("CCI", Self::Cci),
        ("WR", Self::Wr),
        ("ROC", Self::Roc),
        ("MOM", Self::Mom),
        ("OBV", Self::Obv),
        ("CMF", Self::Cmf),
        ("VORTEX", Self::Vortex),
    ];
}

pub fn calculate(
    bars: &[Bar],
    indicator: Indicator,
    n: usize,
    k: usize,
    d: usize,
    mode: SumMode,
) -> Vec<Line> {
    use Indicator::*;
    let browser = matches!(mode, SumMode::Browser);
    match indicator {
        Obv => {
            let mut total = 0.0;
            let points = bars
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    if i == 0 {
                        return Point::Integer(0);
                    }
                    let delta = b.close - bars[i - 1].close;
                    let side = if browser && delta.is_nan() {
                        delta
                    } else if delta > 0.0 {
                        1.0
                    } else if delta < 0.0 {
                        -1.0
                    } else {
                        0.0
                    };
                    total += side * b.volume;
                    Point::Number(total)
                })
                .collect();
            vec![Line("main", points)]
        }
        Wma => {
            let (mut total, mut weighted) = (0.0, 0.0);
            let denominator = (n * (n + 1)) as f64 / 2.0;
            vec![line(
                "main",
                bars.iter().enumerate().map(|(i, b)| {
                    weighted += (i + 1).min(n) as f64 * b.close;
                    if i >= n {
                        weighted -= total;
                    }
                    total += b.close - if i >= n { bars[i - n].close } else { 0.0 };
                    (i + 1 >= n).then(|| weighted / denominator)
                }),
            )]
        }
        Roc | Mom => vec![line(
            "main",
            bars.iter().enumerate().map(|(i, b)| {
                let prev = bars.get(i.checked_sub(n)?)?.close;
                let diff = b.close - prev;
                if indicator == Mom {
                    Some(diff)
                } else {
                    (prev != 0.0).then(|| 100.0 * diff / prev)
                }
            }),
        )],
        Vwma | Cmf => {
            let volume = rolling_sum(&bars.iter().map(|b| Some(b.volume)).collect::<Vec<_>>(), n);
            let flow = rolling_sum(
                &bars
                    .iter()
                    .map(|b| {
                        Some(if indicator == Vwma {
                            b.close * b.volume
                        } else if b.high == b.low {
                            0.0
                        } else {
                            (2.0 * b.close - b.high - b.low) / (b.high - b.low) * b.volume
                        })
                    })
                    .collect::<Vec<_>>(),
                n,
            );
            vec![line(
                "main",
                flow.into_iter().zip(volume).map(|(f, v)| {
                    let v = v?;
                    let f = f?;
                    (v != 0.0 && !(browser && v.is_nan())).then(|| f / v)
                }),
            )]
        }
        Cci => {
            let typical: Vec<_> = bars
                .iter()
                .map(|b| Some((b.high + b.low + b.close) / 3.0))
                .collect();
            let means = average(&typical, n);
            let output = means
                .into_iter()
                .enumerate()
                .map(|(i, mean)| {
                    let Some(mean) = mean else { return Point::Gap };
                    let x = typical[i].unwrap();
                    let deviations = typical[i + 1 - n..=i]
                        .iter()
                        .map(|v| Some((v.unwrap() - mean).abs()));
                    let tolerance = f64::EPSILON * 1.0_f64.max(x.abs()).max(mean.abs()) * 8.0;
                    if browser {
                        let sum: f64 = deviations.flatten().sum();
                        if sum / n as f64 <= tolerance {
                            Point::Integer(0)
                        } else {
                            Point::Number((x - mean) / (0.015 * sum / n as f64))
                        }
                    } else {
                        let deviation = window_total(deviations, mode).unwrap() / n as f64;
                        if deviation > tolerance {
                            Point::Number((x - mean) / (0.015 * deviation))
                        } else {
                            Point::Integer(0)
                        }
                    }
                })
                .collect();
            vec![Line("main", output)]
        }
        Dc | Wr | Stoch => {
            let highs = extreme(&bars.iter().map(|b| b.high).collect::<Vec<_>>(), n, true);
            let lows = extreme(&bars.iter().map(|b| b.low).collect::<Vec<_>>(), n, false);
            if indicator == Dc {
                let middle = highs
                    .iter()
                    .zip(&lows)
                    .map(|(h, l)| Some(((*h)? + (*l)?) / 2.0));
                return vec![
                    line("upper", highs.iter().copied()),
                    line("mid", middle),
                    line("lower", lows.iter().copied()),
                ];
            }
            let raw: Vec<_> = bars
                .iter()
                .zip(highs)
                .zip(lows)
                .map(|((b, h), l)| {
                    let (h, l) = (h?, l?);
                    (h != l).then(|| {
                        if indicator == Wr {
                            -100.0 * (h - b.close) / (h - l)
                        } else {
                            100.0 * (b.close - l) / (h - l)
                        }
                    })
                })
                .collect();
            if indicator == Wr {
                return vec![line("main", raw)];
            }
            let ks = average(&raw, k);
            let ds = average(&ks, d);
            vec![line("k", ks), line("d", ds)]
        }
        Vortex => {
            let movement = |f: fn(&Bar, &Bar) -> f64| {
                let mut v = vec![None; bars.len()];
                for (i, w) in bars.windows(2).enumerate() {
                    v[i + 1] = Some(f(&w[0], &w[1]));
                }
                rolling_sum(&v, n)
            };
            let tr = movement(|p, b| {
                let spans = [
                    b.high - b.low,
                    (b.high - p.close).abs(),
                    (b.low - p.close).abs(),
                ];
                if spans.iter().any(|x| x.is_nan()) {
                    f64::NAN
                } else {
                    spans.into_iter().fold(f64::NEG_INFINITY, f64::max)
                }
            });
            let ratio = |name, values: Vec<Option<f64>>| {
                line(
                    name,
                    values.into_iter().zip(&tr).map(|(value, total)| {
                        let total = (*total)?;
                        if total <= 0.0 {
                            None
                        } else {
                            Some(value? / total)
                        }
                    }),
                )
            };
            vec![
                ratio("VI+", movement(|p, b| (b.high - p.low).abs())),
                ratio("VI-", movement(|p, b| (b.low - p.high).abs())),
            ]
        }
    }
}
