//! Consolidation boundaries and typical-price volume bins for confirmed analysis candles.
use crate::analysis_strokes::price;
use pyo3::{
    prelude::*,
    types::{PyList, PyTuple},
};

#[derive(Clone, Copy)]
struct Bar {
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
}
type Consolidation = (usize, usize, usize, usize, f64);
type VolumeBand = (usize, usize, f64);
type Ranges = (Option<Consolidation>, Option<VolumeBand>);

fn consolidation(bars: &[Bar]) -> Option<Consolidation> {
    for n in (12..=bars.len()).rev().take(20) {
        let start = n - 12;
        let (mut top, mut bottom) = (start, start);
        for i in start + 1..n {
            if bars[i].high > bars[top].high {
                top = i
            }
            if bars[i].low < bars[bottom].low {
                bottom = i
            }
        }
        let width = bars[top].high - bars[bottom].low;
        let fraction = width / bars[bottom].low;
        if width <= 0. || fraction > 0.08 {
            continue;
        }
        let sample = &bars[start..n];
        let upper = sample
            .iter()
            .filter(|b| bars[top].high - b.high <= width * 0.12)
            .count();
        let lower = sample
            .iter()
            .filter(|b| b.low - bars[bottom].low <= width * 0.12)
            .count();
        if upper >= 2 && lower >= 2 {
            return Some((top, bottom, upper, lower, fraction));
        }
    }
    None
}

#[pyfunction]
pub fn range_tests(py: Python<'_>, rows: &Bound<'_, PyAny>) -> PyResult<Option<Ranges>> {
    if !(rows.is_exact_instance_of::<PyList>() || rows.is_exact_instance_of::<PyTuple>()) {
        return Ok(None);
    }
    let count = rows.len()?;
    if count < 12 {
        return Ok(Some((None, None)));
    }
    let mut bars = Vec::with_capacity(count);
    let mut exact = true;
    let limit = (1u64 << 53) as f64 / (4. * (count as f64 + 1.));
    for incoming in rows.try_iter()? {
        let r = incoming?;
        if !(r.is_exact_instance_of::<PyList>() || r.is_exact_instance_of::<PyTuple>())
            || r.len()? < 6
        {
            return Ok(None);
        }
        let raw = r.get_item(5)?;
        let (Some(high), Some(low), Some(close), Some(volume)) = (
            price(&r.get_item(2)?, limit),
            price(&r.get_item(3)?, limit),
            price(&r.get_item(4)?, limit),
            if raw.is_none() {
                Some(0.)
            } else {
                price(&raw, limit)
            },
        ) else {
            return Ok(None);
        };
        if low <= 0.
            || close < low
            || close > high
            || high > f64::MAX / 32.
            || volume < 0.
            || volume > f64::MAX / (count as f64 + 1.)
        {
            return Ok(None);
        }
        exact &= volume.fract() == 0. && volume <= limit;
        bars.push(Bar {
            high,
            low,
            close,
            volume,
        });
    }
    let range = consolidation(&bars);
    let low = bars.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
    let high = bars
        .iter()
        .map(|b| b.high)
        .fold(f64::NEG_INFINITY, f64::max);
    if high <= low {
        return Ok(Some((range, None)));
    }
    let mut bins: [Vec<usize>; 8] = std::array::from_fn(|_| vec![]);
    let mut weights = [0.; 8];
    let mut total = 0.;
    for (i, b) in bars.iter().enumerate() {
        let typical = (b.high + b.low + b.close) / 3.;
        let scaled = 8. * (typical - low) / (high - low);
        if !scaled.is_finite() || scaled <= -1. {
            return Ok(None);
        }
        let bin = (scaled as usize).min(7);
        bins[bin].push(i);
        weights[bin] += b.volume;
        total += b.volume;
    }
    if !exact {
        // Python 3.11 and 3.12 sum fractional volumes differently. Preserve the running
        // interpreter's rounding when comparing nearly tied bins or the 25% boundary.
        let sum = py.import("builtins")?.getattr("sum")?;
        let amount = |indices: &[usize]| -> PyResult<f64> {
            let terms = PyList::empty(py);
            for &i in indices {
                if bars[i].volume == 0. {
                    terms.append(0)?
                } else {
                    terms.append(rows.get_item(i)?.get_item(5)?)?
                }
            }
            sum.call1((terms,))?.extract()
        };
        total = amount(&(0..count).collect::<Vec<_>>())?;
        for (j, members) in bins.iter().enumerate() {
            weights[j] = amount(members)?;
        }
    }
    if total <= 0. {
        return Ok(Some((range, None)));
    }
    let mut best = 0;
    for i in 1..8 {
        if weights[i] > weights[best] {
            best = i
        }
    }
    let share = weights[best] / total;
    if bins[best].len() < 3 || share < 0.25 {
        return Ok(Some((range, None)));
    }
    let from = low + (high - low) * best as f64 / 8.;
    let to = low + (high - low) * (best + 1) as f64 / 8.;
    let mut inside = bins[best]
        .iter()
        .copied()
        .filter(|&i| (from..=to).contains(&bars[i].close));
    let Some(first) = inside.next() else {
        return Ok(Some((range, None)));
    };
    let (mut bottom, mut top) = (first, first);
    for i in inside {
        if bars[i].close < bars[bottom].close {
            bottom = i
        }
        if bars[i].close > bars[top].close {
            top = i
        }
    }
    Ok(Some((
        range,
        (bars[top].close > bars[bottom].close).then_some((bottom, top, share)),
    )))
}
