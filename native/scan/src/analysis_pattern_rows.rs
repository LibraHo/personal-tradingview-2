//! Convert both the packed float detector and exact-number path to chart points.
//! Keep integers intact for V1 geometry hashes, including values above 2^53.
use crate::analysis_patterns::price_patterns;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
    IntoPyObjectExt,
};

type Obj<'py> = Bound<'py, PyAny>;
type Point<'py> = (usize, Obj<'py>);
type Edge<'py> = (Point<'py>, Point<'py>);
type Turn = (usize, usize);
struct Chart<'a, 'py> {
    bars: &'a Obj<'py>,
    last: usize,
    out: Bound<'py, PyList>,
}
impl<'py> Chart<'_, 'py> {
    fn value(&self, i: usize, col: usize) -> PyResult<Obj<'py>> {
        self.bars.get_item(i)?.get_item(col)
    }
    fn wick(&self, i: usize, col: usize) -> PyResult<Point<'py>> {
        Ok((i, self.value(i, col)?))
    }
    fn add(
        &self,
        label: &str,
        status: &str,
        count: usize,
        level: Obj<'py>,
        paths: Vec<Edge<'py>>,
    ) -> PyResult<()> {
        let value: String = level.call_method1("__format__", (".4g",))?.extract()?;
        let evidence = if label.ends_with("旗形") {
            format!("旗杆幅度 {value}，整理区两侧反向倾斜。")
        } else if label.ends_with("趋势线") {
            format!("{count} 个转折点触及趋势线，末端参考价 {value}。")
        } else {
            format!("{count} 个相近的转折点，颈线 {value}。")
        };
        let shape = PyDict::new(self.bars.py());
        shape.set_item("label", label)?;
        shape.set_item("status", status)?;
        shape.set_item("evidence", evidence)?;
        shape.set_item("paths", paths)?;
        self.out.append(shape)
    }
    fn volatility(&self) -> PyResult<Obj<'py>> {
        let py = self.bars.py();
        let ranges = PyList::empty(py);
        for i in self.last.saturating_sub(14).max(1)..=self.last {
            let close = self.value(i - 1, 4)?;
            let high = self.value(i, 2)?;
            let low = self.value(i, 3)?;
            let top = if close.gt(&high)? { &close } else { &high };
            let bottom = if close.lt(&low)? { &close } else { &low };
            ranges.append(top.sub(bottom)?)?;
        }
        py.import("statistics")?.call_method1("median", (ranges,))
    }
    fn extreme(&self, start: usize, end: usize, col: usize, sign: i32) -> PyResult<usize> {
        let mut best = start;
        for i in start + 1..end {
            if self
                .value(i, col)?
                .mul(sign)?
                .gt(self.value(best, col)?.mul(sign)?)?
            {
                best = i;
            }
        }
        Ok(best)
    }
    fn reversal(&self, indices: &[usize], col: usize, sign: i32, vol: &Obj<'py>) -> PyResult<()> {
        let other = 5 - col;
        'end: for end in (1..indices.len()).rev() {
            let newest = indices[end];
            if newest.saturating_add(18) < self.last {
                break;
            }
            let mut hits = vec![newest];
            let mut peaks = Vec::new();
            let mut floor = self.value(newest, col)?.mul(sign)?;
            let mut top = floor.clone();
            for &a in indices[..end].iter().rev() {
                let b = *hits.last().unwrap();
                if b.saturating_sub(a) < 4 {
                    break;
                }
                let v = self.value(a, col)?.mul(sign)?;
                let low = if v.lt(&floor)? { &v } else { &floor };
                let high = if v.gt(&top)? { &v } else { &top };
                if high.sub(low)?.gt(vol)? {
                    break;
                }
                let peak = self.extreme(a + 1, b, other, sign)?;
                if self
                    .value(peak, other)?
                    .mul(sign)?
                    .sub(high)?
                    .lt(vol.mul(1.6)?)?
                {
                    break;
                }
                peaks.push(peak);
                hits.push(a);
                (floor, top) = (low.clone(), high.clone());
            }
            if peaks.is_empty() {
                continue;
            }
            for i in newest + 1..=self.last {
                if self.value(i, 4)?.mul(sign)?.lt(floor.sub(vol)?)? {
                    continue 'end;
                }
            }
            let mut neck = self.value(*peaks.last().unwrap(), other)?.mul(sign)?;
            for i in peaks.iter().rev().skip(1) {
                let v = self.value(*i, other)?.mul(sign)?;
                if v.gt(&neck)? {
                    neck = v;
                }
            }
            let mut path = Vec::new();
            for &i in &hits {
                path.push(self.wick(i, col)?);
            }
            for &i in &peaks {
                path.push(self.wick(i, other)?);
            }
            path.sort_by_key(|point| point.0);
            let mut edges: Vec<_> = path
                .windows(2)
                .map(|w| (w[0].clone(), w[1].clone()))
                .collect();
            let level = neck.mul(sign)?;
            edges.push(((path[0].0, level.clone()), (self.last, level.clone())));
            let label = match (col, hits.len() > 2) {
                (3, false) => "W 底",
                (3, true) => "多重底",
                (2, false) => "M 顶",
                _ => "多重顶",
            };
            let status = if self.value(self.last, 4)?.mul(sign)?.gt(neck)? {
                "收盘突破颈线"
            } else {
                "候选"
            };
            return self.add(label, status, hits.len(), level, edges);
        }
        Ok(())
    }
    fn trend(&self, indices: &[usize], col: usize, sign: i32, vol: &Obj<'py>) -> PyResult<()> {
        for end in (2..indices.len()).rev() {
            let c = indices[end];
            if c.saturating_add(18) < self.last {
                continue;
            }
            let mut best = None;
            'base: for (k, &a) in indices[..end - 1].iter().enumerate() {
                if c.saturating_sub(a) < 8 {
                    continue;
                }
                let start = self.value(a, col)?;
                let slope = self.value(c, col)?.sub(&start)?.div(c - a)?;
                if slope.mul(sign)?.mul(c - a)?.lt(vol)? {
                    continue;
                }
                let line = |i: usize| start.add(slope.mul(i as i64 - a as i64)?);
                let mut count = 0;
                for &i in &indices[k..=end] {
                    if self
                        .value(i, col)?
                        .sub(line(i)?)?
                        .abs()?
                        .le(vol.mul(0.45)?)?
                    {
                        count += 1;
                    }
                }
                if count < 3 {
                    continue;
                }
                for i in a..=self.last {
                    if self
                        .value(i, col)?
                        .sub(line(i)?)?
                        .mul(sign)?
                        .lt(vol.mul(-0.65)?)?
                    {
                        continue 'base;
                    }
                }
                let rank = (count, c - a, a);
                if best.as_ref().is_none_or(|(old, _)| rank > *old) {
                    best = Some((rank, line(self.last)?));
                }
            }
            if let Some(((count, _, a), level)) = best {
                let label = if col == 3 {
                    "上升支撑趋势线"
                } else {
                    "下降压力趋势线"
                };
                return self.add(
                    label,
                    "有效测试",
                    count,
                    level.clone(),
                    vec![(self.wick(a, col)?, (self.last, level))],
                );
            }
        }
        Ok(())
    }
    fn flag(&self, turns: &[Turn], col: usize, sign: i32, vol: &Obj<'py>) -> PyResult<()> {
        let other = 5 - col;
        'start: for &(a, column) in turns.iter().rev() {
            if column != col || a < 4 || !(6..=22).contains(&self.last.saturating_sub(a)) {
                continue;
            }
            let base = self.extreme(a.saturating_sub(10), a, other, -sign)?;
            let pole = self.value(a, col)?;
            let height = pole.sub(self.value(base, other)?)?.mul(sign)?;
            if height.lt(vol.mul(4)?)? {
                continue;
            }
            let later = |target: usize| {
                turns
                    .iter()
                    .filter(move |&&(i, c)| i > a && c == target)
                    .map(|&(i, _)| i)
            };
            let Some(b) = later(col).next_back() else {
                continue;
            };
            let mut opposed = later(other);
            let (Some(c), Some(d)) = (opposed.next(), opposed.next_back()) else {
                continue;
            };
            if c >= b || b - a < 4 || d.saturating_sub(c) < 3 {
                continue;
            }
            let bottom = self.value(c, other)?;
            let m = self.value(b, col)?.sub(&pole)?.div(b - a)?;
            let n = self.value(d, other)?.sub(&bottom)?.div(d - c)?;
            if m.mul(sign)?.ge(0)?
                || n.mul(sign)?.ge(0)?
                || m.sub(&n)?.abs()?.mul((b - a).max(d - c))?.gt(vol)?
            {
                continue;
            }
            let first = |i: usize| pole.add(m.mul(i - a)?);
            let second = |i: usize| bottom.add(n.mul(i - c)?);
            let end = b.max(d);
            for i in c..=end {
                let upper = first(i)?;
                let lower = second(i)?;
                let opposite = self.value(i, other)?;
                if upper.sub(&lower)?.mul(sign)?.le(0)?
                    || self
                        .value(i, col)?
                        .sub(&upper)?
                        .mul(sign)?
                        .gt(vol.mul(0.65)?)?
                    || lower.sub(&opposite)?.mul(sign)?.gt(vol.mul(0.65)?)?
                    || pole.sub(&opposite)?.mul(sign)?.gt(height.mul(0.65)?)?
                {
                    continue 'start;
                }
            }
            let close = self.value(self.last, 4)?;
            if close
                .sub(second(self.last)?)?
                .mul(sign)?
                .lt(vol.mul(-0.65)?)?
            {
                continue;
            }
            let status = if close.sub(first(self.last)?)?.mul(sign)?.gt(0)? {
                "收盘突破旗面"
            } else {
                "候选"
            };
            let paths = vec![
                (self.wick(base, other)?, self.wick(a, col)?),
                ((a, first(a)?), (end, first(end)?)),
                ((c, second(c)?), (end, second(end)?)),
            ];
            return self.add(
                if sign == 1 {
                    "上升旗形"
                } else {
                    "下降旗形"
                },
                status,
                0,
                height,
                paths,
            );
        }
        Ok(())
    }
}

#[pyfunction]
pub fn chart_patterns_exact<'py>(
    bars: &Obj<'py>,
    turns: &Obj<'py>,
) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(bars.py());
    if bars.len()? < 12 {
        return Ok(out);
    }
    let chart = Chart {
        bars,
        last: bars.len()? - 1,
        out,
    };
    let vol = chart.volatility()?;
    if !vol.le(0)? {
        let turns: Vec<Turn> = turns.extract()?;
        for (col, sign) in [(3, 1), (2, -1)] {
            let indices: Vec<_> = turns
                .iter()
                .filter_map(|&(i, c)| (c == col).then_some(i))
                .collect();
            chart.reversal(&indices, col, sign, &vol)?;
            chart.trend(&indices, col, sign, &vol)?;
        }
        chart.flag(&turns, 2, 1, &vol)?;
        chart.flag(&turns, 3, -1, &vol)?;
    }
    Ok(chart.out)
}

#[pyfunction]
pub fn chart_patterns<'py>(bars: &Obj<'py>, turns: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
    let py = bars.py();
    let Some(shapes) = price_patterns(py, bars, turns)? else {
        return chart_patterns_exact(bars, turns);
    };
    let chart = Chart {
        bars,
        last: bars.len()?.saturating_sub(1),
        out: PyList::empty(py),
    };
    let point = |(i, wick, computed): (usize, Option<Turn>, f64)| -> PyResult<Point<'py>> {
        let value = if let Some((index, col)) = wick {
            chart.value(index, col)?
        } else {
            computed.into_bound_py_any(py)?
        };
        Ok((i, value))
    };
    for (label, status, count, level, edges) in shapes {
        let mut paths = Vec::new();
        for (a, b) in edges {
            paths.push((point(a)?, point(b)?));
        }
        chart.add(label, status, count, level.into_bound_py_any(py)?, paths)?;
    }
    Ok(chart.out)
}
