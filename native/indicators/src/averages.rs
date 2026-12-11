//! Bull and Bear Index and volume-weighted average prices.
use crate::{extra::Bar, window_average, window_total, SumMode};

pub fn bbi(closes: &[Option<f64>], periods: &[f64], mode: SumMode) -> Vec<Option<f64>> {
    (0..closes.len())
        .map(|i| {
            let means = periods.iter().map(|&period| {
                if period >= 1. && i as f64 >= period - 1. {
                    let start = (i as f64 - period + 1.) as usize;
                    window_average(&closes[start..=i], period, mode)
                } else {
                    None
                }
            });
            window_total(means, mode).map(|sum| sum / periods.len() as f64)
        })
        .collect()
}

pub fn vwap(bars: &[Bar], reset: &[u8], browser: bool) -> Vec<Option<f64>> {
    let (mut pv, mut volume) = (0., 0.);
    bars.iter()
        .zip(reset)
        .map(|(bar, reset)| {
            if *reset != 0 {
                pv = 0.;
                volume = 0.;
            }
            pv += (bar.high + bar.low + bar.close) / 3. * bar.volume;
            volume += bar.volume;
            (volume != 0. && !(browser && volume.is_nan())).then(|| pv / volume)
        })
        .collect()
}
