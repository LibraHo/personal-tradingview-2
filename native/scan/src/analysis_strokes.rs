//! Chan inclusion merges and alternating fractal paths. Anchors reference original wick rows.
use nas_market_indicators::swings;
use pyo3::{
    prelude::*,
    types::{PyFloat, PyInt, PyList, PyTuple},
};

/// Normal prices stay in the GIL-free f64 kernel. Unbounded prices retain their original
/// arithmetic and comparison semantics while following the same path-selection algorithm.
trait Price: Clone {
    fn gt(&self, other: &Self) -> PyResult<bool>;
    fn lt(&self, other: &Self) -> PyResult<bool>;
    fn le(&self, other: &Self) -> PyResult<bool>;
    fn ge(&self, other: &Self) -> PyResult<bool>;
    fn travel(&self, high: &Self, low: &Self) -> PyResult<Self>;
    fn max<'a>(&'a self, other: &'a Self) -> PyResult<&'a Self> {
        Ok(if other.gt(self)? { other } else { self })
    }
    fn min<'a>(&'a self, other: &'a Self) -> PyResult<&'a Self> {
        Ok(if other.lt(self)? { other } else { self })
    }
}
impl Price for f64 {
    fn gt(&self, other: &Self) -> PyResult<bool> {
        Ok(self > other)
    }
    fn lt(&self, other: &Self) -> PyResult<bool> {
        Ok(self < other)
    }
    fn le(&self, other: &Self) -> PyResult<bool> {
        Ok(self <= other)
    }
    fn ge(&self, other: &Self) -> PyResult<bool> {
        Ok(self >= other)
    }
    fn travel(&self, high: &Self, low: &Self) -> PyResult<Self> {
        Ok(self + high - low)
    }
}
impl Price for Bound<'_, PyAny> {
    fn gt(&self, other: &Self) -> PyResult<bool> {
        PyAnyMethods::gt(self, other)
    }
    fn lt(&self, other: &Self) -> PyResult<bool> {
        PyAnyMethods::lt(self, other)
    }
    fn le(&self, other: &Self) -> PyResult<bool> {
        PyAnyMethods::le(self, other)
    }
    fn ge(&self, other: &Self) -> PyResult<bool> {
        PyAnyMethods::ge(self, other)
    }
    fn travel(&self, high: &Self, low: &Self) -> PyResult<Self> {
        self.add(high)?.sub(low)
    }
}

struct Candle {
    start: usize,
    direction: i8,
    high: usize,
    low: usize,
}
struct Path<N> {
    index: usize,
    top: bool,
    length: usize,
    travel: N,
    parent: Option<usize>,
}

pub(super) fn audit_blocks(rows: &[(f64,f64)]) -> PyResult<Vec<(usize,usize,usize)>> {
    Ok(merge_with_seed(rows, true)?.iter().map(|c|(c.start,c.high,c.low)).collect())
}

fn merge<N: Price>(rows: &[(N, N)]) -> PyResult<Vec<Candle>> {
    merge_with_seed(rows, false)
}

fn merge_with_seed<N: Price>(rows: &[(N, N)], envelope: bool) -> PyResult<Vec<Candle>> {
    let mut candles: Vec<Candle> = Vec::new();
    let mut direction = 0;
    for (index, (high, low)) in rows.iter().enumerate() {
        if let Some(last) = candles.last_mut() {
            let prev_high = &rows[last.high].0;
            let prev_low = &rows[last.low].1;
            if high.gt(prev_high)? && low.gt(prev_low)? {
                direction = 1;
            } else if high.lt(prev_high)? && low.lt(prev_low)? {
                direction = -1;
            } else {
                match direction {
                    1 => {
                        if high.gt(prev_high)? {
                            last.high = index;
                        }
                        if low.gt(prev_low)? {
                            last.low = index;
                        }
                    }
                    -1 => {
                        if high.lt(prev_high)? {
                            last.high = index;
                        }
                        if low.lt(prev_low)? {
                            last.low = index;
                        }
                    }
                    _ if envelope => {
                        // Until direction is known, the audit keeps the first range's envelope.
                        if high.gt(prev_high)? { last.high = index; }
                        if low.lt(prev_low)? { last.low = index; }
                    }
                    _ => {
                        *last = Candle {
                            start: last.start,
                            direction,
                            high: index,
                            low: index,
                        };
                    }
                }
                continue;
            }
        }
        candles.push(Candle {
            start: index,
            direction,
            high: index,
            low: index,
        });
    }
    Ok(candles)
}

// Chart-only geometry, built from the same inclusion pass as stroke selection.
pub(super) fn inclusion_view(rows: &[(f64, f64)], times: &[i64]) -> PyResult<serde_json::Value> {
    let candles = merge(rows)?;
    let mut groups = Vec::new();
    let mut turns = Vec::new();
    let high = |c: &Candle| rows[c.high].0;
    let low = |c: &Candle| rows[c.low].1;
    for (i, b) in candles.iter().enumerate() {
        let end = candles.get(i+1).map_or(rows.len(), |next| next.start) - 1;
        if end > b.start {
            groups.push((times[b.start], times[end], high(b), low(b), b.direction));
        }
        if i == 0 || i+1 == candles.len() { continue; }
        let (a, c) = (&candles[i-1], &candles[i+1]);
        let pending = i+2 == candles.len();
        if high(b)>high(a).max(high(c)) && low(b)>low(a).max(low(c)) {
            turns.push((times[b.high], high(b), true, pending));
        } else if low(b)<low(a).min(low(c)) && high(b)<high(a).min(high(c)) {
            turns.push((times[b.low], low(b), false, pending));
        }
    }
    Ok(serde_json::json!({"groups":groups,"turns":turns}))
}

pub(super) fn recent_fractals(rows: &[(f64, f64)]) -> PyResult<Vec<(usize, usize)>> {
    let merged = merge(rows)?;
    let mut out = Vec::new();
    for triple in merged.windows(3).rev().take(12) {
        let [a,b,c] = triple else { continue };
        let high = |p: &Candle| rows[p.high].0;
        let low = |p: &Candle| rows[p.low].1;
        let point = if high(b)>high(a).max(high(c)) && low(b)>low(a).max(low(c)) {
            (b.high,2)
        } else if low(b)<low(a).min(low(c)) && high(b)<high(a).min(high(c)) {
            (b.low,3)
        } else {continue};
        if !out.iter().any(|&(_,col)| col==point.1) {out.push(point);}
        if out.len()==2 {break;}
    }
    Ok(out)
}

fn anchors<N: Price>(rows: &[(N, N)], zero: N, six: bool) -> PyResult<(usize, Vec<(usize, usize)>)> {
    let candles = merge(rows)?;
    let high = |c: &Candle| &rows[c.high].0;
    let low = |c: &Candle| &rows[c.low].1;
    let mut paths: Vec<Path<N>> = Vec::new();
    let mut best: Option<usize> = None;
    let mut extremes = Vec::with_capacity(candles.len());
    for (left, three) in candles.windows(3).enumerate() {
        let (a, b, c) = (&three[0], &three[1], &three[2]);
        let top = high(b).gt(high(a).max(high(c))?)? && low(b).gt(low(a).max(low(c))?)?;
        let bottom = low(b).lt(low(a).min(low(c))?)? && high(b).lt(high(a).min(high(c))?)?;
        if !top && !bottom {
            continue;
        }
        let index = left + 1;
        let (mut peak, mut trough) = (high(b), low(b));
        extremes.clear();
        for candle in candles[..=index].iter().rev() {
            peak = peak.max(high(candle))?;
            trough = trough.min(low(candle))?;
            extremes.push((peak, trough));
        }
        let mut path = Path {
            index,
            top,
            length: 1,
            travel: zero.clone(),
            parent: None,
        };
        for (k, previous) in paths.iter().enumerate() {
            if top == previous.top || index - previous.index < (if six {3} else {4}) {
                continue;
            }
            let other = &candles[previous.index];
            let (peak, trough) = if top { (b, other) } else { (other, b) };
            let (max, min) = extremes[index - previous.index];
            if low(peak).le(low(trough))?
                || high(peak).le(high(trough))?
                || high(peak).lt(max)?
                || low(trough).gt(min)?
            {
                continue;
            }
            if six {
                // Compare both complete three-candle fractals, not just their middle bars.
                let (t,b)=if top {(index,previous.index)} else {(previous.index,index)};
                let top_low=low(&candles[t-1]).min(low(&candles[t+1]))?;
                let bottom_high=high(&candles[b-1]).max(high(&candles[b+1]))?;
                if top_low.le(low(trough))? || bottom_high.ge(high(peak))? {continue}
            }
            let travel = previous.travel.travel(high(peak), low(trough))?;
            let length = previous.length + 1;
            if length > path.length || (length == path.length && travel.gt(&path.travel)?) {
                path.length = length;
                path.travel = travel;
                path.parent = Some(k);
            }
        }
        // Fractals arrive in time order. Within one endpoint the DP above
        // maximizes continuity, then travel. Across endpoints prefer recency
        // once three valid legs exist. A lone pivot or isolated pair must
        // never displace an established path.
        let preferred = match best {
            None => true,
            Some(_) if path.length >= 4 => true,
            Some(k) => {
                path.length > paths[k].length
                    || (path.length == paths[k].length && path.travel.ge(&paths[k].travel)?)
            }
        };
        if preferred {
            best = Some(paths.len());
        }
        paths.push(path);
    }
    let mut result = Vec::new();
    while let Some(k) = best {
        let path = &paths[k];
        let candle = &candles[path.index];
        result.push(if path.top {
            (candle.high, 2)
        } else {
            (candle.low, 3)
        });
        best = path.parent;
    }
    result.reverse();
    Ok((candles.len(), result))
}

pub(super) fn local_path(rows: &[(f64, f64)]) -> PyResult<Vec<(usize, usize)>> {
    Ok(anchors(rows, 0., false)?.1)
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
#[pyo3(signature=(bars,six=false))]
pub fn history_anchors(py: Python<'_>, bars: &Bound<'_, PyAny>, six:bool) -> PyResult<Option<Vec<(usize,usize)>>> {
    let Some(rows) = wick_rows(bars)? else { return Ok(None) };
    Ok(Some(py.allow_threads(|| anchors(&rows, 0., six))?.1))
}

#[pyfunction]
pub fn stroke_anchors(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
) -> PyResult<Option<(usize, Vec<(usize, usize)>)>> {
    let Some(rows) = wick_rows(bars)? else {
        return Ok(None);
    };
    Ok(Some(py.allow_threads(|| anchors(&rows, 0., false))?))
}

#[pyfunction]
pub fn wick_pivots(
    py: Python<'_>,
    bars: &Bound<'_, PyAny>,
) -> PyResult<Option<Vec<(usize, usize)>>> {
    let Some(rows) = wick_rows(bars)? else {
        return Ok(None);
    };
    Ok(Some(py.allow_threads(|| swings::pivots(&rows))))
}

fn turns<N: Price>(rows: &[(N, N)]) -> PyResult<Vec<(usize, usize)>> {
    let mut result = Vec::new();
    for (start, five) in rows.windows(5).enumerate() {
        let (mut upper, mut lower) = (&five[0].0, &five[0].1);
        for &(ref high, ref low) in [&five[1], &five[3], &five[4]] {
            upper = upper.max(high)?;
            lower = lower.min(low)?;
        }
        let peak = five[2].0.gt(upper)?;
        let trough = five[2].1.lt(lower)?;
        if peak != trough {
            result.push((start + 2, if peak { 2 } else { 3 }));
        }
    }
    Ok(result)
}

#[pyfunction]
pub fn analysis_pivots(bars: &Bound<'_, PyAny>) -> PyResult<Vec<(usize, usize)>> {
    if let Some(result) = wick_pivots(bars.py(), bars)? {
        return Ok(result);
    }
    if bars.len()? < 5 {
        return Ok(Vec::new());
    }
    let mut rows = Vec::new();
    for row in bars.try_iter()? {
        let row = row?;
        rows.push((row.get_item(2)?, row.get_item(3)?));
    }
    turns(&rows)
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
    Ok(py.allow_threads(|| swings::chain(&rows, items)))
}

#[pyfunction]
pub fn analysis_stroke_points<'py>(
    bars: &Bound<'py, PyAny>,
) -> PyResult<(usize, Bound<'py, PyList>)> {
    stroke_points_for(bars,false)
}

pub fn stroke_points_for<'py>(bars:&Bound<'py,PyAny>,six:bool) -> PyResult<(usize,Bound<'py,PyList>)> {
    let py=bars.py();
    let result=if six {
        let rows=wick_rows(bars)?.ok_or_else(|| pyo3::exceptions::PyValueError::new_err("六根成笔需要有效行情"))?;
        Some(py.allow_threads(|| anchors(&rows,0.,true))?)
    } else {stroke_anchors(py,bars)?};
    let (count, positions, original) = if let Some(result) = result {
        (result.0, result.1, bars.clone())
    } else {
        let original = PyList::empty(py);
        let mut wicks = Vec::new();
        for row in bars.try_iter()? {
            let row = row?;
            let fields = py.get_type::<PyList>().call1((&row,))?;
            let n = fields.len()?;
            if n < 4 {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "not enough values to unpack (expected at least 4, got {n})"
                )));
            }
            wicks.push((fields.get_item(2)?, fields.get_item(3)?));
            original.append(fields)?;
        }
        let (count, positions) = anchors(&wicks, 0_i32.into_pyobject(py)?.into_any(), false)?;
        (count, positions, original.into_any())
    };
    let points = PyList::empty(py);
    for (index, column) in positions {
        let row = original.get_item(index)?;
        points.append(point(&row, &column.into_pyobject(py)?.into_any())?)?;
    }
    Ok((count, points))
}

#[pyfunction]
pub fn analysis_swing_points<'py>(
    bars: &Bound<'py, PyAny>,
    turns: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let py = bars.py();
    let points = PyList::empty(py);
    if let Some(indices) = swing_chain(py, bars, turns)? {
        for (row, column) in indices {
            points.append(point(
                &bars.get_item(row)?,
                &column.into_pyobject(py)?.into_any(),
            )?)?;
        }
        return Ok(points);
    }
    let mut chain: Vec<(Bound<'py, PyAny>, Bound<'py, PyAny>)> = Vec::new();
    for turn in turns.try_iter()? {
        let turn = turn?;
        let mut pair = turn.try_iter()?;
        let mut item = |n| {
            pair.next().transpose()?.ok_or_else(|| {
                pyo3::exceptions::PyValueError::new_err(format!(
                    "not enough values to unpack (expected 2, got {n})"
                ))
            })
        };
        let index = item(0)?;
        let column = item(1)?;
        if pair.next().transpose()?.is_some() {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "too many values to unpack (expected 2)",
            ));
        }
        if let Some((prior, kind)) = chain.last() {
            let edge = |i: &Bound<'py, PyAny>, c| bars.get_item(i)?.get_item(c);
            if column.eq(kind)? {
                if (column.eq(2)? && PyAnyMethods::ge(&edge(&index, 2)?, edge(prior, 2)?)?)
                    || (column.eq(3)? && PyAnyMethods::le(&edge(&index, 3)?, edge(prior, 3)?)?)
                {
                    *chain.last_mut().expect("previous anchor") = (index, column);
                }
            } else if PyAnyMethods::ge(&index.sub(prior)?, 4)?
                && ((column.eq(2)? && PyAnyMethods::gt(&edge(&index, 2)?, edge(prior, 3)?)?)
                    || (column.eq(3)? && PyAnyMethods::lt(&edge(&index, 3)?, edge(prior, 2)?)?))
            {
                chain.push((index, column));
            }
        } else {
            chain.push((index, column));
        }
    }
    for (index, column) in &chain[chain.len().saturating_sub(7)..] {
        points.append(point(&bars.get_item(index)?, column)?)?;
    }
    Ok(points)
}

fn point<'py>(
    row: &Bound<'py, PyAny>,
    column: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
    let p = pyo3::types::PyDict::new(row.py());
    p.set_item("time", row.get_item(0)?)?;
    p.set_item("price", row.get_item(column)?)?;
    Ok(p)
}
