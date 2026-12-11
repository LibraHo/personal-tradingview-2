//! SixPulse vote and diagnostic series used by the chart and market scanner.
use super::{
    extra::{average, extreme, Bar},
    window_total, SumMode,
};

pub const PARAMS: [&str; 19] = [
    "fast",
    "slow",
    "signal",
    "kdjPeriod",
    "smoothK",
    "smoothD",
    "rsiFast",
    "rsiSlow",
    "lwrPeriod",
    "lwrSmooth1",
    "lwrSmooth2",
    "bbi1",
    "bbi2",
    "bbi3",
    "bbi4",
    "mtmFast",
    "mtmFastSmooth",
    "mtmSlow",
    "mtmSlowSmooth",
];
pub const LINES: [&str; 18] = [
    "MACD",
    "KDJ",
    "RSI",
    "LWR",
    "BBI",
    "MTM",
    "SCORE",
    "DIFF",
    "DEA",
    "K",
    "D",
    "RSI1",
    "RSI2",
    "LWR1",
    "LWR2",
    "BBI_VALUE",
    "MMS",
    "MMM",
];
pub type Series = Vec<Option<f64>>;
type Slice<'a> = &'a [Option<f64>];

pub fn smooth(values: Slice<'_>, period: usize, exponential: bool) -> Series {
    let alpha = if exponential {
        2.0 / (period as f64 + 1.0)
    } else {
        1.0 / period as f64
    };
    let mut last = None;
    values
        .iter()
        .map(|point| {
            let value = (*point)?;
            let next = last.map_or(value, |old| old + (value - old) * alpha);
            last = Some(next);
            Some(next)
        })
        .collect()
}

fn ratios(numerator: Slice<'_>, denominator: Slice<'_>) -> Series {
    numerator
        .iter()
        .zip(denominator)
        .map(|(a, b)| {
            let b = (*b)?;
            if b == 0.0 {
                None
            } else {
                Some(100.0 * (*a)? / b)
            }
        })
        .collect()
}

fn oscillator(
    bars: &[Bar],
    highs: &[f64],
    lows: &[f64],
    period: usize,
    first: usize,
    second: usize,
    negative: bool,
) -> (Series, Series) {
    let high = extreme(highs, period, true);
    let low = extreme(lows, period, false);
    let raw = bars
        .iter()
        .zip(high)
        .zip(low)
        .map(|((bar, high), low)| {
            let (high, low) = (high?, low?);
            if high == low {
                None
            } else {
                Some(100.0 * (bar.close - if negative { high } else { low }) / (high - low))
            }
        })
        .collect::<Vec<_>>();
    let a = smooth(&raw, first, false);
    let b = smooth(&a, second, false);
    (a, b)
}

pub fn calculate(bars: &[Bar], p: &[usize; 19], sum: SumMode) -> Vec<Series> {
    let &[fast, slow, signal, k_period, k_smooth, d_smooth, rsi_fast, rsi_slow, l_period, l1, l2, b1, b2, b3, b4, m_fast, m_fast_smooth, m_slow, m_slow_smooth] =
        p;
    let close: Series = bars.iter().map(|b| Some(b.close)).collect();
    let highs: Vec<_> = bars.iter().map(|b| b.high).collect();
    let lows: Vec<_> = bars.iter().map(|b| b.low).collect();
    let diff: Series = smooth(&close, fast, true)
        .into_iter()
        .zip(smooth(&close, slow, true))
        .map(|(a, b)| Some(a? - b?))
        .collect();
    let dea = smooth(&diff, signal, true);
    let (k, d) = oscillator(bars, &highs, &lows, k_period, k_smooth, d_smooth, false);
    let (lwr1, lwr2) = oscillator(bars, &highs, &lows, l_period, l1, l2, true);
    let change: Series = (0..bars.len())
        .map(|i| i.checked_sub(1).map(|j| bars[i].close - bars[j].close))
        .collect();
    let absolute: Series = change.iter().map(|v| v.map(f64::abs)).collect();
    let up: Series = change
        .iter()
        .map(|v| v.map(|n| if n < 0.0 { 0.0 } else { n }))
        .collect();
    let rsi = |n| ratios(&smooth(&up, n, false), &smooth(&absolute, n, false));
    let (rsi1, rsi2) = (rsi(rsi_fast), rsi(rsi_slow));
    let means = [b1, b2, b3, b4].map(|n| average(&close, n));
    let bbi: Series = (0..bars.len())
        .map(|i| window_total(means.iter().map(|v| v[i]), sum).map(|v| v / 4.0))
        .collect();
    let momentum = |n, m| {
        ratios(
            &smooth(&smooth(&change, n, true), m, true),
            &smooth(&smooth(&absolute, n, true), m, true),
        )
    };
    let (mms, mmm) = (
        momentum(m_fast, m_fast_smooth),
        momentum(m_slow, m_slow_smooth),
    );
    let pairs = [
        (&diff, &dea),
        (&k, &d),
        (&rsi1, &rsi2),
        (&lwr1, &lwr2),
        (&close, &bbi),
        (&mms, &mmm),
    ];
    let mut output: Vec<Series> = pairs
        .into_iter()
        .map(|(a, b)| {
            a.iter()
                .zip(b)
                .map(|(x, y)| Some(if (*x)? > (*y)? { 1.0 } else { 0.0 }))
                .collect()
        })
        .collect();
    let score = (0..bars.len())
        .map(|i| output.iter().map(|row| row[i]).sum())
        .collect();
    output.extend([
        score, diff, dea, k, d, rsi1, rsi2, lwr1, lwr2, bbi, mms, mmm,
    ]);
    output
}

pub const SIGNALS: [&str; 5] = ["REDS", "GREENS", "ENTRY", "EXIT", "STATE"];
pub fn signals(votes: &[Series], enter: f64, leave: f64, live: bool) -> [Series; 5] {
    let size = votes[0].len();
    let mut output = std::array::from_fn(|_| Vec::with_capacity(size));
    let mut holding = false;
    for i in 0..size {
        let red: Option<f64> = votes.iter().map(|row| row[i]).sum();
        let green = red.map(|count| votes.len() as f64 - count);
        let mut flags = [None; 3];
        if let (Some(r), Some(g)) = (red, green) {
            if live || i + 1 < size {
                let buy = !holding && r >= enter;
                let sell = holding && g >= leave;
                holding = buy || (holding && !sell);
                flags = [buy, sell, holding].map(|v| Some(if v { 1.0 } else { 0.0 }));
            }
        }
        for (line, value) in output
            .iter_mut()
            .zip([red, green, flags[0], flags[1], flags[2]])
        {
            line.push(value);
        }
    }
    output
}
