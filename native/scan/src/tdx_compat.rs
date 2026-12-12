//! Evaluate data-only graph nodes with Python numeric semantics for noncanonical inputs.
//! Compiled catalog graphs use the GIL-free Rust indicator crate for ordinary OHLCV rows.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PySlice, PyString},
};
type Obj<'py> = Bound<'py, PyAny>;
fn unpack_error(expected: usize, got: usize) -> PyErr {
    if got > expected {
        PyValueError::new_err(format!("too many values to unpack (expected {expected})"))
    } else {
        PyValueError::new_err(format!(
            "not enough values to unpack (expected {expected}, got {got})"
        ))
    }
}

fn node_parts<'py>(node: &Obj<'py>) -> PyResult<[Obj<'py>; 3]> {
    let parts: Vec<_> = node.try_iter()?.take(4).collect::<PyResult<_>>()?;
    parts
        .try_into()
        .map_err(|parts: Vec<_>| unpack_error(3, parts.len()))
}

struct Runtime<'py> {
    builtins: Obj<'py>,
    math: Obj<'py>,
}

impl<'py> Runtime<'py> {
    fn new(py: Python<'py>) -> PyResult<Self> {
        Ok(Self {
            builtins: py.import("builtins")?.into_any(),
            math: py.import("math")?.into_any(),
        })
    }
    fn finite(&self, n: &Obj<'py>) -> PyResult<bool> {
        self.math.call_method1("isfinite", (n,))?.is_truthy()
    }
    fn integer(&self, n: &Obj<'py>) -> PyResult<Obj<'py>> {
        self.builtins.call_method1("int", (n,))
    }
    fn repeat(&self, value: &Obj<'py>, count: usize) -> PyResult<Obj<'py>> {
        PyList::new(value.py(), [value])?.as_any().mul(count)
    }
    fn fields(&self, bars: &Obj<'py>, nodes: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let py = bars.py();
        let fields = PyDict::new(py);
        for key in ["open", "high", "low", "close", "volume", "turnover"] {
            let col = PyList::empty(py);
            for bar in bars.try_iter()? {
                let bar = bar?;
                if key != "turnover" {
                    col.append(bar.get_item(key)?)?;
                    continue;
                }
                let v = bar.call_method1("get", (key,))?;
                if (v.is_instance_of::<PyInt>() || v.is_instance_of::<PyFloat>())
                    && self.finite(&v)?
                    && v.gt(0)?
                {
                    col.append(v)?;
                } else {
                    col.append(py.None())?;
                }
            }
            fields.set_item(key, col)?;
        }
        for node in nodes.try_iter()? {
            if node_parts(&node?)?[0].eq("inst_control")? {
                for key in ["chip_winner_95", "chip_cost_85"] {
                    let col = PyList::empty(py);
                    for bar in bars.try_iter()? {
                        let extras = bar?.call_method1("get", ("fields", PyDict::new(py)))?;
                        col.append(extras.call_method1("get", (key,))?)?;
                    }
                    fields.set_item(key, col)?;
                }
                break;
            }
        }
        Ok(fields)
    }
    fn session(&self, bars: &Obj<'py>, args: &Obj<'py>, volume: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = bars.py();
        let out = PyList::empty(py);
        let clocks = args.get_item(PySlice::new(py, 2, isize::MAX, 1))?;
        let slots = clocks.len()?.max(1);
        let window = self.integer(&args.get_item(1)?)?;
        let mut history = PyList::empty(py).into_any();
        let mut last = py.None().into_bound(py);
        let mut current = self.repeat(&last, slots)?;
        for (i, bar) in bars.try_iter()?.enumerate() {
            let stamp = bar?.call_method1("get", ("time",))?;
            if !(stamp.is_instance_of::<PyInt>() || stamp.is_instance_of::<PyFloat>())
                || !self.finite(&stamp)?
            {
                out.append(py.None())?;
                continue;
            }
            let parts = self
                .builtins
                .call_method1("divmod", (self.integer(&stamp)?.add(28800)?, 86400))?;
            let day = parts.get_item(0)?;
            let clock = parts.get_item(1)?;
            if day.ne(&last)? {
                if !last.is_none() {
                    history.call_method1("append", (&current,))?;
                    let slice = self
                        .builtins
                        .call_method1("slice", (window.neg()?, py.None()))?;
                    history = history.get_item(slice)?;
                }
                last = day;
                current = self.repeat(&py.None().into_bound(py), slots)?;
            }
            let v = volume.get_item(i)?;
            if (!clocks.is_empty()? && !clocks.contains(&clock)?)
                || v.is_none()
                || !self.finite(&v)?
                || v.lt(0)?
            {
                out.append(py.None())?;
                continue;
            }
            let slot = if clocks.is_empty()? {
                0
            } else {
                clocks.call_method1("index", (&clock,))?.extract()?
            };
            let prev = PyList::empty(py);
            for row in history.try_iter()? {
                prev.append(row?.get_item(slot)?)?;
            }
            current.set_item(slot, &v)?;
            if window.eq(prev.len())? && !prev.contains(py.None())? {
                let base = self.builtins.call_method1("sum", (&prev,))?.div(&window)?;
                if base.gt(0)? {
                    out.append(v.div(base)?)?;
                    continue;
                }
            }
            out.append(py.None())?;
        }
        Ok(out.into_any())
    }
    fn run(
        &self,
        op: &str,
        args: &Obj<'py>,
        columns: &Bound<'py, PyList>,
        bars: &Obj<'py>,
        n: usize,
    ) -> PyResult<Obj<'py>> {
        let py = bars.py();
        let out = PyList::empty(py);
        let none = || py.None().into_bound(py);
        if op == "session_volume_ratio" {
            return self.session(bars, args, &columns.get_item(0)?);
        }
        let mut last = none();
        let mut until = (-1_i32).into_pyobject(py)?.into_any();
        let mut active = false;
        let window = if matches!(op, "ma" | "sum" | "hhv" | "llv" | "ref") {
            Some(self.integer(&args.get_item(1)?)?)
        } else {
            None
        };
        if matches!(op, "dma" | "latch") {
            if columns.is_empty() {
                return Ok(out.into_any());
            }
            if n > 0 && columns.len() != 2 {
                return Err(unpack_error(2, columns.len()));
            }
        } else if matches!(op, "smooth" | "available" | "filter") {
            columns.get_item(0)?;
        }
        for i in 0..n {
            let idx = i.into_pyobject(py)?.into_any();
            let arg = |j: usize| columns.get_item(j)?.get_item(i);
            let data = match op {
                "ma" | "sum" | "hhv" | "llv" => {
                    let window = window.as_ref().unwrap();
                    let start = idx.sub(window)?.add(1)?;
                    let start = if start.lt(0)? {
                        0_i32.into_pyobject(py)?.into_any()
                    } else {
                        start
                    };
                    let slice = self.builtins.call_method1("slice", (start, i + 1))?;
                    let w = columns.get_item(0)?.get_item(slice)?;
                    if !window.eq(w.len()?)?
                        || w.try_iter()?
                            .try_fold(false, |found, v| Ok::<_, PyErr>(found || v?.is_none()))?
                    {
                        none()
                    } else {
                        let f = match op {
                            "hhv" => "max",
                            "llv" => "min",
                            _ => "sum",
                        };
                        let v = self.builtins.call_method1(f, (&w,))?;
                        if op == "ma" {
                            v.div(window)?
                        } else {
                            v
                        }
                    }
                }
                "smooth" | "dma" => {
                    let x = arg(0)?;
                    let weight = || {
                        if op == "dma" {
                            arg(1)
                        } else {
                            args.get_item(1)
                        }
                    };
                    let valid_weight = || -> PyResult<bool> {
                        let w = weight()?;
                        Ok(!w.is_none() && w.ge(0)? && w.le(1)?)
                    };
                    if x.is_none() || (op == "dma" && !valid_weight()?) {
                        none()
                    } else {
                        last = if last.is_none() {
                            x
                        } else {
                            last.add(x.sub(&last)?.mul(weight()?)?)?
                        };
                        last.clone()
                    }
                }
                "ref" => {
                    let window = window.as_ref().unwrap();
                    if idx.ge(window)? {
                        columns.get_item(0)?.get_item(idx.sub(window)?)?
                    } else {
                        none()
                    }
                }
                "filter" => {
                    let x = arg(0)?;
                    let hit = !x.is_none() && x.is_truthy()? && idx.gt(&until)?;
                    if hit {
                        until = idx.add(self.integer(&args.get_item(1)?)?)?;
                    }
                    if x.is_none() {
                        none()
                    } else {
                        (hit as i32).into_pyobject(py)?.into_any()
                    }
                }
                "latch" => {
                    active = !arg(1)?.is_truthy()? && (active || arg(0)?.is_truthy()?);
                    (active as i32).into_pyobject(py)?.into_any()
                }
                "barscount" => (i + 1).into_pyobject(py)?.into_any(),
                "cn_volume" => {
                    let row = bars.get_item(i)?;
                    let symbol = row.call_method1("get", ("symbol", ""))?;
                    if py
                        .import("re")?
                        .call_method1("fullmatch", (r"(SH|SZ)\.[036]\d{5}", symbol))?
                        .is_truthy()?
                    {
                        row.get_item("volume")?.div(100)?
                    } else {
                        none()
                    }
                }
                "date_gate" => {
                    let dt = py.import("datetime")?;
                    let kw = PyDict::new(py);
                    kw.set_item("hours", 8)?;
                    let offset = dt.getattr("timedelta")?.call((), Some(&kw))?;
                    let zone = dt.call_method1("timezone", (offset,))?;
                    let stamp = bars.get_item(i)?.call_method1("get", ("time", 0))?;
                    let local = dt
                        .getattr("datetime")?
                        .call_method1("fromtimestamp", (stamp, zone))?;
                    let ok =
                        !(local.getattr("year")?.ge(2099)? && local.getattr("month")?.gt(2)?);
                    (ok as i32).into_pyobject(py)?.into_any()
                }
                "available" => (!arg(0)?.is_none() as i32).into_pyobject(py)?.into_any(),
                _ => {
                    let vals = PyList::empty(py);
                    for col in columns.iter() {
                        vals.append(col.get_item(i)?)?;
                    }
                    if op == "if" {
                        let x = vals.get_item(0)?;
                        if x.is_none() {
                            none()
                        } else {
                            vals.get_item(if x.is_truthy()? { 1 } else { 2 })?
                        }
                    } else if vals.iter().any(|v| v.is_none()) {
                        none()
                    } else {
                        let x = vals.get_item(0)?;
                        let y = if vals.len() > 1 {
                            vals.get_item(1)?
                        } else {
                            0_i32.into_pyobject(py)?.into_any()
                        };
                        if op == "cross" {
                            if i == 0 {
                                none()
                            } else {
                                let a = columns.get_item(0)?.get_item(i - 1)?;
                                let b = columns.get_item(1)?.get_item(i - 1)?;
                                if a.is_none() || b.is_none() {
                                    none()
                                } else {
                                    ((a.le(b)? && x.gt(y)?) as i32)
                                        .into_pyobject(py)?
                                        .into_any()
                                }
                            }
                        } else {
                            let int = |x: bool| (x as i32).into_pyobject(py).unwrap().into_any();
                            let z = match op {
                                "div" if y.is_truthy()? => x.div(y)?,
                                "mod" if y.is_truthy()? => x.rem(y)?,
                                "div" | "mod" => none(),
                                "add" => x.add(y)?,
                                "sub" => x.sub(y)?,
                                "mul" => x.mul(y)?,
                                "min" | "max" => self.builtins.call_method1(op, (&vals,))?,
                                "ceil" => self.math.call_method1("ceil", (x,))?,
                                "abs" => x.abs()?,
                                "gt" => int(x.gt(y)?),
                                "ge" => int(x.ge(y)?),
                                "lt" => int(x.lt(y)?),
                                "le" => int(x.le(y)?),
                                "eq" => int(x.eq(y)?),
                                "and" | "or" => int(self
                                    .builtins
                                    .call_method1(
                                        if op == "and" { "all" } else { "any" },
                                        (&vals,),
                                    )?
                                    .is_truthy()?),
                                "not" => int(!x.is_truthy()?),
                                _ => {
                                    return Err(PyValueError::new_err(format!(
                                        "Unknown formula operation: {op}"
                                    )))
                                }
                            };
                            if !z.is_none() && !self.finite(&z)? {
                                none()
                            } else {
                                z
                            }
                        }
                    }
                }
            };
            out.append(data)?;
        }
        Ok(out.into_any())
    }
}

#[pyfunction]
pub fn evaluate_graph<'py>(bars: &Obj<'py>, nodes: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = bars.py();
    let rt = Runtime::new(py)?;
    let size = bars.len()?;
    let values = rt.fields(bars, nodes)?;
    for node in nodes.try_iter()? {
        let [key, op, args] = node_parts(&node?)?;
        let op = op.extract::<String>()?;
        let cols = PyList::empty(py);
        for arg in args.try_iter()? {
            let arg = arg?;
            cols.append(if arg.is_instance_of::<PyString>() {
                values.as_any().get_item(arg)?
            } else {
                rt.repeat(&arg, size)?
            })?;
        }
        values.set_item(key, rt.run(&op, &args, &cols, bars, size)?)?;
    }
    Ok(values)
}
