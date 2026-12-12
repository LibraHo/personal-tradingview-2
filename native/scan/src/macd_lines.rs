//! Wave lines at the Python API boundary. Keep exact price comparisons for
//! numeric objects (including integers beyond binary64 precision).
use crate::macd_events::macd_wave_events;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;
type Event = (u32, u32, u32);
pub const STRUCTURE: [&str; 6] = [
    "顶部钝化",
    "底部钝化",
    "顶部结构",
    "底部结构",
    "顶部钝化消失",
    "底部钝化消失",
];
pub const DIVERGENCE: [&str; 2] = ["顶背离", "底背离"];

#[pyfunction]
pub fn two_digits<'py>(value: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = value.py();
    if !value.is_truthy()? {
        return Ok(0_i32.into_pyobject(py)?.into_any());
    }
    let math = py.import("math")?;
    let exponent = math
        .call_method1("floor", (math.call_method1("log10", (value.abs()?,))?,))?
        .sub(1)?;
    let step = 10_i32
        .into_pyobject(py)?
        .as_any()
        .pow(exponent, py.None())?;
    let rounded = math
        .call_method1("floor", (value.abs()?.div(&step)?.add(1e-10)?,))?
        .mul(step)?;
    math.call_method1("copysign", (rounded, value))
}

fn lines<'py>(
    py: Python<'py>,
    names: &[&str],
    bars: usize,
    events: Vec<Event>,
    wave: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    let values = names
        .iter()
        .map(|name| {
            let column = PyList::new(py, std::iter::repeat_n(0, bars))?;
            out.set_item(name, &column)?;
            Ok(column)
        })
        .collect::<PyResult<Vec<_>>>()?;
    for (index, side, kind) in events {
        let col = if wave { kind * 2 + side } else { side };
        values[col as usize].set_item(index as usize, 1)?;
    }
    Ok(out)
}

fn valid(math: &Obj<'_>, row: &[&Obj<'_>]) -> PyResult<bool> {
    for v in row {
        if v.is_none() || !math.call_method1("isfinite", (*v,))?.is_truthy()? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn signed<'py>(value: &Obj<'py>, side: usize) -> PyResult<Obj<'py>> {
    (if side == 0 { 1_i32 } else { -1_i32 })
        .into_pyobject(value.py())?
        .as_any()
        .mul(value)
}

#[pyfunction]
pub fn divergence_lines<'py>(bars: &Obj<'py>, dif: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = bars.py();
    let count = bars.len()?;
    if let (Ok(b), Ok(d)) = (
        bars.downcast_exact::<PyList>(),
        dif.downcast_exact::<PyList>(),
    ) {
        if let Some(events) = macd_wave_events(py, b, d, None, None)? {
            return lines(py, &DIVERGENCE, count, events, false);
        }
    }
    let math = py.import("math")?;
    let zipped = py.import("builtins")?.call_method1("zip", (bars, dif))?;
    let mut prior: [Option<(Obj<'py>, Obj<'py>)>; 2] = [None, None];
    let mut run = 0;
    let mut events = Vec::new();
    for (i, row) in zipped.try_iter()?.enumerate() {
        let row = row?;
        let bar = row.get_item(0)?;
        if !valid(
            math.as_any(),
            &[
                &bar.get_item("high")?,
                &bar.get_item("low")?,
                &row.get_item(1)?,
            ],
        )? {
            prior = [None, None];
            run = 0;
            continue;
        }
        run += 1;
        if run < 5 {
            continue;
        }
        let pivot = i - 2;
        for (side, key) in ["high", "low"].iter().enumerate() {
            let price = signed(&bars.get_item(pivot)?.get_item(key)?, side)?;
            let level = signed(&dif.get_item(pivot)?, side)?;
            let mut extreme = true;
            for neighbor in [pivot - 2, pivot - 1, pivot + 1, pivot + 2] {
                if !price.gt(signed(&bars.get_item(neighbor)?.get_item(key)?, side)?)?
                    || !level.gt(signed(&dif.get_item(neighbor)?, side)?)?
                {
                    extreme = false;
                    break;
                }
            }
            if extreme {
                if let Some((p, d)) = &prior[side] {
                    if price.gt(p)? && level.lt(d)? {
                        events.push((i as u32, side as u32, 3));
                    }
                }
                prior[side] = Some((price, level));
            }
        }
    }
    lines(py, &DIVERGENCE, count, events, false)
}

#[derive(Default)]
struct Wave<'py> {
    side: Option<usize>,
    price: Option<Obj<'py>>,
    level: f64,
    length: usize,
    formed: bool,
    completed: usize,
    references: [Vec<(Obj<'py>, f64)>; 2],
    pending: [Option<f64>; 2],
    previous: Option<f64>,
}

impl<'py> Wave<'py> {
    fn observe(
        &mut self,
        i: usize,
        side: usize,
        close: &Obj<'py>,
        hist: &Obj<'py>,
        value: f64,
        events: &mut Vec<Event>,
    ) -> PyResult<()> {
        let price = signed(close, side)?;
        let sign = if side == 0 { 1. } else { -1. };
        let level = sign * value;
        if self.side != Some(side) {
            if let Some(old) = self.side {
                if self.completed > 0 {
                    let refs = &mut self.references[old];
                    refs.truncate(1);
                    refs.insert(0, (self.price.take().unwrap(), self.level));
                }
                self.completed += 1;
            }
            self.side = Some(side);
            self.price = Some(price.clone());
            self.level = level;
            self.length = 0;
            self.formed = false;
        }
        if !self.price.as_ref().unwrap().gt(&price)? {
            self.price = Some(price.clone());
        }
        self.level = self.level.max(level);
        self.length += usize::from(hist.ne(0)?);
        let was_pending = self.pending[side].is_some();
        if self.length >= 2 && (!self.formed || self.previous.is_some_and(|p| level > sign * p)) {
            for (p, d) in &self.references[side] {
                if price.le(p)? {
                    break;
                }
                if self.level <= *d {
                    self.pending[side] =
                        Some(self.pending[side].unwrap_or(f64::NEG_INFINITY).max(*d));
                }
            }
        }
        if !was_pending && self.pending[side].is_some() {
            events.push((i as u32, side as u32, 0));
            self.formed = false;
        }
        if let Some(previous) = self.previous {
            for (polarity, candidate) in self.pending.iter_mut().enumerate() {
                let Some(reference) = *candidate else {
                    continue;
                };
                if polarity == side && !was_pending {
                    continue;
                }
                let sign = if polarity == 0 { 1. } else { -1. };
                let cleared = sign * value > reference;
                if cleared || sign * value < sign * previous {
                    events.push((i as u32, polarity as u32, if cleared { 2 } else { 1 }));
                    if polarity == side {
                        self.formed = !cleared;
                    }
                    *candidate = None;
                }
            }
        }
        if self.pending[1 - side].take().is_some() {
            events.push((i as u32, (1 - side) as u32, 2));
        }
        Ok(())
    }
}

#[pyfunction]
pub fn structure_lines<'py>(
    bars: &Obj<'py>,
    dif: &Obj<'py>,
    hist: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = bars.py();
    let count = bars.len()?;
    if let (Ok(b), Ok(d), Ok(h)) = (
        bars.downcast_exact::<PyList>(),
        dif.downcast_exact::<PyList>(),
        hist.downcast_exact::<PyList>(),
    ) {
        let round = pyo3::wrap_pyfunction!(two_digits, py)?;
        if let Some(events) = macd_wave_events(py, b, d, Some(h), Some(round.as_any()))? {
            return lines(py, &STRUCTURE, count, events, true);
        }
    }
    let math = py.import("math")?;
    let zipped = py
        .import("builtins")?
        .call_method1("zip", (bars, dif, hist))?;
    let mut wave = Wave::default();
    let mut events = Vec::new();
    for (i, row) in zipped.try_iter()?.enumerate() {
        let row = row?;
        let close = row.get_item(0)?.get_item("close")?;
        let d = row.get_item(1)?;
        let h = row.get_item(2)?;
        if !valid(math.as_any(), &[&close, &d, &h])? {
            wave = Wave::default();
            continue;
        }
        let value = two_digits(&d)?.extract::<f64>()?;
        let side = if h.gt(0)? {
            Some(0)
        } else if h.lt(0)? {
            Some(1)
        } else {
            wave.side
        };
        if let Some(side) = side {
            wave.observe(i, side, &close, &h, value, &mut events)?;
        }
        wave.previous = Some(value);
    }
    lines(py, &STRUCTURE, count, events, true)
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    module.add("STRUCTURE_LINES", PyTuple::new(py, STRUCTURE)?)?;
    module.add("DIVERGENCE_LINES", PyTuple::new(py, DIVERGENCE)?)?;
    module.add_function(wrap_pyfunction!(structure_lines, module)?)?;
    module.add_function(wrap_pyfunction!(divergence_lines, module)?)?;
    module.add_function(wrap_pyfunction!(two_digits, module)?)?;
    Ok(())
}
