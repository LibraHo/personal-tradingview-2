//! Support/resistance candidates. A suffix of close extrema answers the later-breach test.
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
}

type Hit = (usize, usize, usize, f64);

fn levels(bars: &[Bar], reference: f64) -> Vec<Hit> {
    if bars.len() < 5 || reference <= 0. {
        return vec![];
    }
    let mut ranges: Vec<_> = bars
        .windows(2)
        .rev()
        .take(14)
        .map(|p| p[1].high.max(p[0].close) - p[1].low.min(p[0].close))
        .collect();
    ranges.sort_by(f64::total_cmp);
    let mid = ranges.len() / 2;
    let volatility = if ranges.len() % 2 == 0 {
        (ranges[mid - 1] + ranges[mid]) / 2.
    } else {
        ranges[mid]
    };
    if volatility <= 0. {
        return vec![];
    }
    let band = volatility * 0.25;
    let mut suffix = vec![(0., 0.); bars.len()];
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for (i, b) in bars.iter().enumerate().rev() {
        low = low.min(b.close);
        high = high.max(b.close);
        suffix[i] = (low, high);
    }
    let mut result = Vec::new();
    for (col, direction) in [(3, 1.), (2, -1.)] {
        let at = |b: Bar| if col == 3 { b.low } else { b.high };
        let mut touches = Vec::new();
        for (start, five) in bars.windows(5).enumerate() {
            let i = start + 2;
            let level = at(five[2]);
            let distance = direction * (reference - level);
            if !(distance > 0. && distance <= 3. * volatility) {
                continue;
            }
            if [five[0], five[1], five[3], five[4]]
                .iter()
                .any(|b| direction * (at(*b) - level) < 0.)
            {
                continue;
            }
            let reaction =
                (direction * (five[3].close - level)).max(direction * (five[4].close - level));
            let (lo, hi) = suffix[i + 1];
            let worst = if col == 3 { lo } else { hi };
            if reaction < 0.75 * volatility || direction * (worst - level) < -band {
                continue;
            }
            touches.push((i, level, reaction));
        }
        let mut best = None;
        let mut best_rank = f64::INFINITY;
        for &(i, level, reaction) in &touches {
            let mut last = None;
            let mut count = 0usize;
            for &(j, other, _) in &touches {
                if (other - level).abs() <= band && last.is_none_or(|k| j >= k + 3) {
                    count += 1;
                    last = Some(j);
                }
            }
            let distance = (reference - level).abs() / volatility;
            let rank = distance / (1. + 0.35 * (count - 1).min(3) as f64);
            // Equal scores prefer the more recent test.
            if rank <= best_rank {
                best_rank = rank;
                best = Some((i, col, count, reaction));
            }
        }
        result.extend(best);
    }
    result
}

#[pyfunction]
pub fn level_tests(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
    reference: &Bound<'_, PyAny>,
) -> PyResult<Option<Vec<Hit>>> {
    if !(bars.is_exact_instance_of::<PyList>() || bars.is_exact_instance_of::<PyTuple>()) {
        return Ok(None);
    }
    let count = bars.len()?;
    if count < 5 {
        return Ok(Some(vec![]));
    }
    let limit = (1u64 << 53) as f64 / (4. * (count as f64 + 1.));
    let Some(reference) = price(reference, limit) else {
        return Ok(None);
    };
    let mut data = Vec::with_capacity(count);
    for item in bars.try_iter()? {
        let row = item?;
        if !(row.is_exact_instance_of::<PyList>() || row.is_exact_instance_of::<PyTuple>())
            || row.len()? < 5
        {
            return Ok(None);
        }
        let (Some(high), Some(low), Some(close)) = (
            price(&row.get_item(2)?, limit),
            price(&row.get_item(3)?, limit),
            price(&row.get_item(4)?, limit),
        ) else {
            return Ok(None);
        };
        if [high, low, close, reference]
            .iter()
            .any(|v| v.abs() > f64::MAX / 16.)
        {
            return Ok(None);
        }
        data.push(Bar { high, low, close });
    }
    Ok(Some(py.allow_threads(|| levels(&data, reference))))
}
