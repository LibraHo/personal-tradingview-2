//! Confirmed-pivot price patterns used by the chart and analysis service.
use crate::analysis_strokes::price;
use pyo3::{
    prelude::*,
    types::{PyList, PyTuple},
};

type Row = [f64; 3]; // high, low, close
type Turn = (usize, usize);
// Keep the original wick's row and column to preserve integer-valued drawing IDs.
type Point = (usize, Option<(usize, usize)>, f64);
type Shape = (&'static str, &'static str, usize, f64, Vec<(Point, Point)>);

fn wick(at: usize, row: usize, col: usize) -> Point {
    (at, Some((row, col + 2)), 0.)
}
fn projected(at: usize, value: f64) -> Point {
    (at, None, value)
}

fn volatility(rows: &[Row]) -> f64 {
    let mut ranges: Vec<_> = (rows.len().saturating_sub(15).max(1)..rows.len())
        .map(|i| rows[i][0].max(rows[i - 1][2]) - rows[i][1].min(rows[i - 1][2]))
        .collect();
    ranges.sort_by(f64::total_cmp);
    let mid = ranges.len() / 2;
    if ranges.len() % 2 == 1 {
        ranges[mid]
    } else {
        (ranges[mid - 1] + ranges[mid]) / 2.
    }
}

fn reversal(rows: &[Row], indices: &[usize], col: usize, sign: f64, vol: f64) -> Option<Shape> {
    let other = 1 - col;
    let last = rows.len() - 1;
    for end in (1..indices.len()).rev() {
        let newest = indices[end];
        if last - newest > 18 {
            break;
        }
        let mut touches = vec![newest];
        let mut middle = Vec::new();
        let mut low = rows[newest][col];
        let mut high = low;
        for &earlier in indices[..end].iter().rev() {
            let after = *touches.last().unwrap();
            let min = low.min(rows[earlier][col]);
            let max = high.max(rows[earlier][col]);
            if after - earlier < 4 || max - min > vol {
                break;
            }
            let mut peak = earlier + 1;
            for i in earlier + 2..after {
                if sign * rows[i][other] > sign * rows[peak][other] {
                    peak = i
                }
            }
            if sign * rows[peak][other] - (sign * min).max(sign * max) < 1.6 * vol {
                break;
            }
            middle.push(peak);
            touches.push(earlier);
            low = min;
            high = max;
        }
        if middle.is_empty() {
            continue;
        }
        let floor = (sign * low).min(sign * high) - vol;
        if rows[newest + 1..].iter().any(|bar| sign * bar[2] < floor) {
            continue;
        }
        middle.reverse();
        let neck = middle
            .iter()
            .copied()
            .reduce(|a, b| {
                if sign * rows[b][other] > sign * rows[a][other] {
                    b
                } else {
                    a
                }
            })
            .unwrap();
        let mut path: Vec<_> = touches
            .iter()
            .map(|&i| wick(i, i, col))
            .chain(middle.iter().map(|&i| wick(i, i, other)))
            .collect();
        path.sort_by_key(|p| p.0);
        let mut edges: Vec<_> = path.windows(2).map(|p| (p[0], p[1])).collect();
        edges.push((wick(path[0].0, neck, other), wick(last, neck, other)));
        let label = match (col, touches.len() > 2) {
            (1, false) => "W 底",
            (1, true) => "多重底",
            (0, false) => "M 顶",
            _ => "多重顶",
        };
        let status = if sign * rows[last][2] > sign * rows[neck][other] {
            "收盘突破颈线"
        } else {
            "候选"
        };
        return Some((label, status, touches.len(), rows[neck][other], edges));
    }
    None
}

fn trend(rows: &[Row], indices: &[usize], col: usize, sign: f64, vol: f64) -> Option<Shape> {
    let last = rows.len() - 1;
    for end in (2..indices.len()).rev() {
        let c = indices[end];
        if last - c > 18 {
            break;
        }
        let mut best = None;
        for (k, &a) in indices[..end - 1].iter().enumerate() {
            if c - a < 8 {
                continue;
            }
            let span = (c - a) as f64;
            let slope = (rows[c][col] - rows[a][col]) / span;
            if sign * slope * span < vol {
                continue;
            }
            let line = |i: usize| rows[a][col] + (i - a) as f64 * slope;
            let hits = indices[k..=end]
                .iter()
                .filter(|&&i| (rows[i][col] - line(i)).abs() <= 0.45 * vol)
                .count();
            if hits < 3 || (a..=last).any(|i| sign * (rows[i][col] - line(i)) < -0.65 * vol) {
                continue;
            }
            let candidate = (hits, c - a, a, line(last));
            if best.is_none_or(|prev| candidate > prev) {
                best = Some(candidate)
            }
        }
        if let Some((hits, _, a, level)) = best {
            let label = if col == 1 {
                "上升支撑趋势线"
            } else {
                "下降压力趋势线"
            };
            return Some((
                label,
                "有效测试",
                hits,
                level,
                vec![(wick(a, a, col), projected(last, level))],
            ));
        }
    }
    None
}

fn flag(rows: &[Row], turns: &[Turn], col: usize, sign: f64, vol: f64) -> Option<Shape> {
    let last = rows.len() - 1;
    let other = 1 - col;
    for &(a, column) in turns.iter().rev() {
        if column != col || a < 4 || !(6..=22).contains(&(last - a)) {
            continue;
        }
        let mut base = a.saturating_sub(10);
        for i in base + 1..a {
            if sign * rows[i][other] < sign * rows[base][other] {
                base = i
            }
        }
        let height = sign * (rows[a][col] - rows[base][other]);
        if height < 4. * vol {
            continue;
        }
        let later = |column| {
            turns
                .iter()
                .filter(move |&&(i, c)| i > a && c == column)
                .map(|&(i, _)| i)
        };
        let Some(b) = later(col).next_back() else {
            continue;
        };
        let mut opposite = later(other);
        let (Some(c), Some(d)) = (opposite.next(), opposite.next_back()) else {
            continue;
        };
        if c >= b || b - a < 4 || d - c < 3 {
            continue;
        }
        let m = (rows[b][col] - rows[a][col]) / (b - a) as f64;
        let n = (rows[d][other] - rows[c][other]) / (d - c) as f64;
        if sign * m >= 0. || sign * n >= 0. || (m - n).abs() * (b - a).max(d - c) as f64 > vol {
            continue;
        }
        let first = |i| rows[a][col] + m * ((i - a) as f64);
        let second = |i| rows[c][other] + n * ((i - c) as f64);
        let end = b.max(d);
        if (c..=end).any(|i| {
            sign * (first(i) - second(i)) <= 0.
                || sign * (rows[i][col] - first(i)) > 0.65 * vol
                || sign * (second(i) - rows[i][other]) > 0.65 * vol
                || sign * (rows[a][col] - rows[i][other]) > 0.65 * height
        }) {
            continue;
        }
        if sign * (rows[last][2] - second(last)) < -0.65 * vol {
            continue;
        }
        let status = if sign * (rows[last][2] - first(last)) > 0. {
            "收盘突破旗面"
        } else {
            "候选"
        };
        let edges = vec![
            (wick(base, base, other), wick(a, a, col)),
            (projected(a, first(a)), projected(end, first(end))),
            (projected(c, second(c)), projected(end, second(end))),
        ];
        return Some((
            if sign > 0. {
                "上升旗形"
            } else {
                "下降旗形"
            },
            status,
            0,
            height,
            edges,
        ));
    }
    None
}

#[pyfunction]
pub fn price_patterns(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
    turns: &Bound<'_, PyAny>,
) -> PyResult<Option<Vec<Shape>>> {
    if !(bars.is_exact_instance_of::<PyList>() || bars.is_exact_instance_of::<PyTuple>()) {
        return Ok(None);
    }
    let count = bars.len()?;
    if count < 12 {
        return Ok(Some(vec![]));
    }
    let mut rows = Vec::with_capacity(count);
    for row in bars.try_iter()? {
        let row = row?;
        if !(row.is_exact_instance_of::<PyList>() || row.is_exact_instance_of::<PyTuple>())
            || row.len()? < 5
        {
            return Ok(None);
        }
        let mut prices = [0.; 3];
        for (i, v) in prices.iter_mut().enumerate() {
            let Some(p) = price(&row.get_item(i + 2)?, (1u64 << 50) as f64) else {
                return Ok(None);
            };
            if p.abs() > f64::MAX / (32. * count as f64) {
                return Ok(None);
            }
            *v = p;
        }
        rows.push(prices)
    }
    if !(turns.is_exact_instance_of::<PyList>() || turns.is_exact_instance_of::<PyTuple>()) {
        return Ok(None);
    }
    let Ok(mut ordered) = turns.extract::<Vec<Turn>>() else {
        return Ok(None);
    };
    if ordered
        .iter()
        .any(|&(i, c)| i >= count || !(2..=3).contains(&c))
        || ordered.windows(2).any(|p| p[0].0 >= p[1].0)
    {
        return Ok(None);
    }
    for (_, c) in &mut ordered {
        *c -= 2
    }
    Ok(Some(py.allow_threads(|| {
        let mut result = Vec::new();
        let vol = volatility(&rows);
        if vol > 0. {
            for (col, sign) in [(1, 1.), (0, -1.)] {
                let indices: Vec<_> = ordered
                    .iter()
                    .filter(|&&(_, c)| c == col)
                    .map(|&(i, _)| i)
                    .collect();
                result.extend(reversal(&rows, &indices, col, sign, vol));
                result.extend(trend(&rows, &indices, col, sign, vol));
            }
            result.extend(flag(&rows, &ordered, 0, 1., vol));
            result.extend(flag(&rows, &ordered, 1, -1., vol));
        }
        result
    })))
}
