//! Chan inclusion merges and alternating fractal paths. Anchors reference original wick rows.
use pyo3::{
    prelude::*,
    types::{PyFloat, PyInt, PyList, PyTuple},
};

#[derive(Clone, Copy)]
struct Candle {
    high: f64,
    low: f64,
    high_row: usize,
    low_row: usize,
}

struct Path {
    index: usize,
    top: bool,
    length: usize,
    travel: f64,
    parent: Option<usize>,
}

fn merge(rows: &[(f64, f64)]) -> Vec<Candle> {
    let mut candles: Vec<Candle> = Vec::new();
    let mut direction = 0;
    for (row, &(high, low)) in rows.iter().enumerate() {
        let candle = Candle {
            high,
            low,
            high_row: row,
            low_row: row,
        };
        if let Some(last) = candles.last_mut() {
            if high > last.high && low > last.low {
                direction = 1
            } else if high < last.high && low < last.low {
                direction = -1
            } else {
                if direction == 0 {
                    *last = candle
                } else {
                    let choose = |new, old| if direction > 0 { new > old } else { new < old };
                    if choose(high, last.high) {
                        last.high = high;
                        last.high_row = row;
                    }
                    if choose(low, last.low) {
                        last.low = low;
                        last.low_row = row;
                    }
                }
                continue;
            }
        }
        candles.push(candle);
    }
    candles
}

fn anchors(rows: &[(f64, f64)]) -> (usize, Vec<(usize, usize)>) {
    let candles = merge(rows);
    let mut paths: Vec<Path> = Vec::new();
    let mut best: Option<usize> = None;
    let mut extremes = vec![(0., 0.); candles.len()];
    for (left, three) in candles.windows(3).enumerate() {
        let (a, b, c) = (three[0], three[1], three[2]);
        let top = b.high > a.high.max(c.high) && b.low > a.low.max(c.low);
        let bottom = b.low < a.low.min(c.low) && b.high < a.high.min(c.high);
        if !top && !bottom {
            continue;
        }
        let index = left + 1;
        let (mut high, mut low) = (b.high, b.low);
        for j in (0..=index).rev() {
            high = high.max(candles[j].high);
            low = low.min(candles[j].low);
            extremes[j] = (high, low);
        }
        let mut path = Path {
            index,
            top,
            length: 1,
            travel: 0.,
            parent: None,
        };
        for (k, prev) in paths.iter().enumerate() {
            if top == prev.top || index - prev.index < 4 {
                continue;
            }
            let other = candles[prev.index];
            let (peak, trough) = if top { (b, other) } else { (other, b) };
            let (high, low) = extremes[prev.index];
            if peak.low <= trough.low
                || peak.high <= trough.high
                || peak.high < high
                || trough.low > low
            {
                continue;
            }
            let travel = prev.travel + peak.high - trough.low;
            if (prev.length + 1, travel) > (path.length, path.travel) {
                path.length = prev.length + 1;
                path.travel = travel;
                path.parent = Some(k);
            }
        }
        if best.is_none_or(|k| (path.length, path.travel) >= (paths[k].length, paths[k].travel)) {
            best = Some(paths.len());
        }
        paths.push(path);
    }
    let mut result = Vec::new();
    while let Some(k) = best {
        let path = &paths[k];
        let candle = candles[path.index];
        result.push(if path.top {
            (candle.high_row, 2)
        } else {
            (candle.low_row, 3)
        });
        if result.len() == 7 {
            break;
        }
        best = path.parent;
    }
    result.reverse();
    (candles.len(), result)
}

pub(super) fn price(value: &Bound<'_, PyAny>, int_limit: f64) -> Option<f64> {
    let integer = value.is_exact_instance_of::<PyInt>();
    if !integer && !value.is_exact_instance_of::<PyFloat>() {
        return None;
    }
    let v = value.extract::<f64>().ok()?;
    // The Python reference uses unbounded integer travel when all values are integral.
    (v.is_finite() && (!integer || v.abs() <= int_limit)).then_some(v)
}

fn wick_rows(bars: &Bound<'_, PyAny>) -> PyResult<Option<Vec<(f64, f64)>>> {
    if !(bars.is_exact_instance_of::<PyList>() || bars.is_exact_instance_of::<PyTuple>()) {
        return Ok(None);
    }
    let count = bars.len()?;
    let limit = (1u64 << 53) as f64 / (2. * (count as f64 + 1.));
    let mut rows = Vec::with_capacity(count);
    for incoming in bars.try_iter()? {
        let row = incoming?;
        if !(row.is_exact_instance_of::<PyList>() || row.is_exact_instance_of::<PyTuple>())
            || row.len()? < 4
        {
            return Ok(None);
        }
        let (Some(high), Some(low)) = (
            price(&row.get_item(2)?, limit),
            price(&row.get_item(3)?, limit),
        ) else {
            return Ok(None);
        };
        rows.push((high, low));
    }
    Ok(Some(rows))
}

#[pyfunction]
pub fn stroke_anchors(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
) -> PyResult<Option<(usize, Vec<(usize, usize)>)>> {
    let Some(rows) = wick_rows(bars)? else {
        return Ok(None);
    };
    Ok(Some(py.allow_threads(|| anchors(&rows))))
}

#[pyfunction]
pub fn wick_pivots(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
) -> PyResult<Option<Vec<(usize, usize)>>> {
    let Some(rows) = wick_rows(bars)? else {
        return Ok(None);
    };
    Ok(Some(py.allow_threads(|| {
        let mut turns = Vec::new();
        for (start, five) in rows.windows(5).enumerate() {
            let (high, low) = five[2];
            let neighbors = [five[0], five[1], five[3], five[4]];
            let peak = neighbors.iter().all(|other| high > other.0);
            let trough = neighbors.iter().all(|other| low < other.1);
            if peak != trough {
                turns.push((start + 2, if peak { 2 } else { 3 }));
            }
        }
        turns
    })))
}

#[pyfunction]
pub fn swing_chain(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
    turns: &Bound<'_, PyAny>,
) -> PyResult<Option<Vec<(usize, usize)>>> {
    let Some(rows) = wick_rows(bars)? else {
        return Ok(None);
    };
    if !(turns.is_exact_instance_of::<PyList>() || turns.is_exact_instance_of::<PyTuple>()) {
        return Ok(None);
    }
    let Ok(items) = turns.extract::<Vec<(usize, usize)>>() else {
        return Ok(None);
    };
    if items
        .iter()
        .any(|&(i, c)| i >= rows.len() || !matches!(c, 2 | 3))
    {
        return Ok(None);
    }
    Ok(Some(py.allow_threads(|| {
        let mut chain: Vec<(usize, usize)> = Vec::new();
        for (index, column) in items {
            let Some(&(last, kind)) = chain.last() else {
                chain.push((index, column));
                continue;
            };
            let (high, low) = rows[index];
            let (prev_high, prev_low) = rows[last];
            if column == kind {
                if (column == 2 && high >= prev_high) || (column == 3 && low <= prev_low) {
                    *chain.last_mut().unwrap() = (index, column);
                }
            } else if index >= last + 4
                && ((column == 2 && high > prev_low) || (column == 3 && low < prev_high))
            {
                chain.push((index, column));
            }
        }
        chain.split_off(chain.len().saturating_sub(7))
    })))
}
