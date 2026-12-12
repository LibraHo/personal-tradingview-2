//! Complete price tests for support/resistance, consolidation and volume profiles.
//! Unbounded integers and noncanonical rows retain the host's exact arithmetic.
use crate::{analysis_levels, analysis_ranges};
use pyo3::{prelude::*, types::PyList};
type Obj<'py> = Bound<'py, PyAny>;
type Hit<'py> = (usize, usize, usize, Obj<'py>);

struct Sample<'py> {
    rows: &'py Obj<'py>,
}

impl<'py> Sample<'py> {
    fn at(&self, index: usize, col: usize) -> PyResult<Obj<'py>> {
        self.rows.get_item(index)?.get_item(col)
    }

    fn extremum(
        &self,
        indices: &[usize],
        column: usize,
        high: bool,
    ) -> PyResult<(usize, Obj<'py>)> {
        let mut index = indices[0];
        let mut value = self.at(index, column)?;
        for &i in &indices[1..] {
            let next = self.at(i, column)?;
            if if high {
                next.gt(&value)?
            } else {
                next.lt(&value)?
            } {
                index = i;
                value = next;
            }
        }
        Ok((index, value))
    }

    fn volume(&self, indices: &[usize]) -> PyResult<Obj<'py>> {
        let py = self.rows.py();
        let values = PyList::empty(py);
        for &i in indices {
            let v = self.at(i, 5)?;
            if v.is_truthy()? {
                values.append(v)?;
            } else {
                values.append(0)?;
            }
        }
        py.import("builtins")?.call_method1("sum", (values,))
    }

    fn consolidation(&self, n: usize) -> PyResult<Option<(usize, usize, usize, usize, Obj<'py>)>> {
        for end in (12..=n).rev().take(20) {
            let window: Vec<_> = (end - 12..end).collect();
            let (top, high) = self.extremum(&window, 2, true)?;
            let (bottom, low) = self.extremum(&window, 3, false)?;
            let width = high.sub(&low)?;
            if width.le(0)? {
                continue;
            }
            let fraction = width.div(&low)?;
            if fraction.gt(0.08)? {
                continue;
            }
            let margin = width.mul(0.12)?;
            let (mut upper, mut lower) = (0, 0);
            for i in window {
                upper += usize::from(high.sub(self.at(i, 2)?)?.le(&margin)?);
                lower += usize::from(self.at(i, 3)?.sub(&low)?.le(&margin)?);
            }
            if upper >= 2 && lower >= 2 {
                return Ok(Some((top, bottom, upper, lower, fraction)));
            }
        }
        Ok(None)
    }

    fn volume_band(&self, n: usize) -> PyResult<Option<(usize, usize, Obj<'py>)>> {
        let py = self.rows.py();
        let all: Vec<_> = (0..n).collect();
        let (_, low) = self.extremum(&all, 3, false)?;
        let (_, high) = self.extremum(&all, 2, true)?;
        let total = self.volume(&all)?;
        if !high.gt(&low)? || !total.gt(0)? {
            return Ok(None);
        }
        let width = high.sub(&low)?;
        let mut bins: [Vec<usize>; 8] = std::array::from_fn(|_| Vec::new());
        let builtins = py.import("builtins")?;
        for i in all {
            let typical = self
                .at(i, 2)?
                .add(self.at(i, 3)?)?
                .add(self.at(i, 4)?)?
                .div(3)?;
            let bucket =
                builtins.call_method1("int", (typical.sub(&low)?.mul(8)?.div(&width)?,))?;
            let index = if bucket.gt(7)? {
                7
            } else if bucket.lt(-8)? {
                // Apply the interpreter's list-index conversion, including integer overflow errors.
                PyList::empty(py).as_any().get_item(bucket)?;
                unreachable!("a negative index cannot address an empty list")
            } else {
                bucket.extract::<i32>()?.rem_euclid(8) as usize
            };
            bins[index].push(i);
        }
        let mut selected = 0;
        let mut amount = self.volume(&bins[0])?;
        for (index, bin) in bins.iter().enumerate().skip(1) {
            let other = self.volume(bin)?;
            if other.gt(&amount)? {
                selected = index;
                amount = other;
            }
        }
        let share = amount.div(total)?;
        if bins[selected].len() < 3 || !share.ge(0.25)? {
            return Ok(None);
        }
        let from = low.add(width.mul(selected)?.div(8)?)?;
        let to = low.add(width.mul(selected + 1)?.div(8)?)?;
        let mut anchors = Vec::new();
        for &i in &bins[selected] {
            let close = self.at(i, 4)?;
            if from.le(&close)? && close.le(&to)? {
                anchors.push(i);
            }
        }
        if anchors.len() < 2 {
            return Ok(None);
        }
        let (bottom, first) = self.extremum(&anchors, 4, false)?;
        let (top, last) = self.extremum(&anchors, 4, true)?;
        Ok(last.gt(first)?.then_some((bottom, top, share)))
    }

    fn volatility(&self, n: usize) -> PyResult<Obj<'py>> {
        let ranges = PyList::empty(self.rows.py());
        for i in 1..n {
            let close = self.at(i - 1, 4)?;
            let high = self.at(i, 2)?;
            let low = self.at(i, 3)?;
            let hi = if close.gt(&high)? { &close } else { &high };
            let lo = if close.lt(&low)? { &close } else { &low };
            let range = hi.sub(lo)?;
            if i >= n.saturating_sub(14) {
                ranges.append(range)?;
            }
        }
        self.rows
            .py()
            .import("statistics")?
            .call_method1("median", (ranges,))
    }

    fn side(
        &self,
        reference: &Obj<'py>,
        volatility: &Obj<'py>,
        n: usize,
        column: usize,
        sign: i32,
    ) -> PyResult<Option<Hit<'py>>> {
        let band = volatility.mul(0.25)?;
        let reach = volatility.mul(3)?;
        let min_reaction = volatility.mul(0.75)?;
        let breached = band.neg()?;
        let mut touches = Vec::new();
        'points: for i in 2..n - 2 {
            let level = self.at(i, column)?;
            let distance = reference.sub(&level)?.mul(sign)?;
            if !distance.gt(0)? || !distance.le(&reach)? {
                continue;
            }
            let offset = |j, col| self.at(j, col)?.sub(&level)?.mul(sign);
            for j in [i - 2, i - 1, i + 1, i + 2] {
                if offset(j, column)?.lt(0)? {
                    continue 'points;
                }
            }
            let one = offset(i + 1, 4)?;
            let two = offset(i + 2, 4)?;
            let reaction = if two.gt(&one)? { two } else { one };
            if reaction.lt(&min_reaction)? {
                continue;
            }
            for j in i + 1..n {
                if offset(j, 4)?.lt(&breached)? {
                    continue 'points;
                }
            }
            touches.push((i, level, reaction));
        }
        let mut best: Option<Obj<'_>> = None;
        let mut hit = None;
        for (i, level, reaction) in &touches {
            let mut last = None;
            let mut count = 0_i32;
            for (j, price, _) in &touches {
                if price.sub(level)?.abs()?.le(&band)? && last.is_none_or(|k| *j >= k + 3) {
                    count += 1;
                    last = Some(*j);
                }
            }
            let rank = reference
                .sub(level)?
                .abs()?
                .div(volatility)?
                .div(1. + 0.35 * f64::from((count - 1).min(3)))?;
            if match &best {
                None => true,
                Some(old) => rank.lt(old)? || rank.eq(old)?,
            } {
                best = Some(rank);
                hit = Some((*i, column, count as usize, reaction.clone()));
            }
        }
        Ok(hit)
    }
}

#[pyfunction]
pub fn analysis_price_ranges<'py>(rows: &'py Obj<'py>) -> PyResult<Obj<'py>> {
    let py = rows.py();
    if let Some(result) = analysis_ranges::range_tests(py, rows)? {
        return Ok(result.into_pyobject(py)?.into_any());
    }
    let n = rows.len()?;
    if n < 12 {
        return Ok((py.None(), py.None()).into_pyobject(py)?.into_any());
    }
    let data = Sample { rows };
    Ok((data.consolidation(n)?, data.volume_band(n)?)
        .into_pyobject(py)?
        .into_any())
}

#[pyfunction]
pub fn analysis_price_levels<'py>(rows: &'py Obj<'py>, reference: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = rows.py();
    if let Some(result) = analysis_levels::level_tests(py, rows, reference)? {
        return Ok(result.into_pyobject(py)?.into_any());
    }
    let out = PyList::empty(py);
    let n = rows.len()?;
    if n >= 5 && !reference.le(0)? {
        let data = Sample { rows };
        let vol = data.volatility(n)?;
        if !vol.le(0)? {
            for (col, sign) in [(3, 1), (2, -1)] {
                if let Some(hit) = data.side(reference, &vol, n, col, sign)? {
                    out.append(hit)?;
                }
            }
        }
    }
    Ok(out.into_any())
}
