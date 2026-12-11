//! Bollinger bands use the population variance over each V1 moving-average window.
use crate::extra::{Line, Point};
use crate::{window_average, window_total, SumMode};

pub fn calculate(
    closes: &[Option<f64>],
    period: f64,
    scale: f64,
    mode: SumMode,
    square: impl Fn(f64) -> f64,
) -> Option<Vec<Line>> {
    let browser = matches!(mode, SumMode::Browser);
    let mut lines =
        ["mid", "upper", "lower"].map(|name| Line(name, Vec::with_capacity(closes.len())));
    for i in 0..closes.len() {
        let points = if (i as f64) < period - 1.0 {
            [Point::Gap; 3]
        } else {
            let start = (i as f64 - period + 1.0) as usize;
            let window = &closes[start..=i];
            let mid = window_average(window, period, mode);
            let base = if browser {
                mid.filter(|v| !v.is_nan() && *v != 0.0).unwrap_or(0.0)
            } else {
                mid?
            };
            let squares = window.iter().map(|v| Some(square(v.unwrap_or(0.0) - base)));
            // JS substitutes zero in the mean calculation only. NaN in a
            // squared deviation propagates through the variance.
            let sum_mode = if browser { SumMode::Plain } else { mode };
            let variance = window_total(squares, sum_mode)? / period;
            if !browser && !variance.is_finite() {
                // CPython raises on overflow of a finite base raised to power 2.
                return None;
            }
            let distance = scale * variance.sqrt();
            [
                mid.into(),
                Point::Number(base + distance),
                Point::Number(base - distance),
            ]
        };
        for (line, point) in lines.iter_mut().zip(points) {
            line.1.push(point);
        }
    }
    Some(Vec::from(lines))
}
