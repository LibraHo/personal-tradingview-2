use nas_market_indicators::{
    tdx::{Graph, Number, Row},
    SumMode,
};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PySet, PyString},
};

fn field(dict: &Bound<'_, PyDict>, key: &str) -> PyResult<Option<Number>> {
    let Some(v) = dict.get_item(key)? else {
        return Ok(Some(Number::Gap));
    };
    if v.is_none() {
        return Ok(Some(Number::Gap));
    }
    let number = if let Ok(n) = v.downcast_exact::<PyFloat>() {
        n.value().is_finite().then(|| Number::Float(n.value()))
    } else if let Ok(n) = v.downcast_exact::<PyInt>() {
        n.extract::<i64>()
            .ok()
            .filter(|v| v.unsigned_abs() <= 1 << 53)
            .map(Number::Int)
    } else {
        None
    };
    Ok(number)
}

fn rows(data: &Bound<'_, PyList>) -> PyResult<Option<Vec<Row>>> {
    let mut rows = Vec::with_capacity(data.len());
    for item in data {
        let Ok(dict) = item.downcast_exact::<PyDict>() else {
            return Ok(None);
        };
        let mut values = [Number::Gap; 8];
        for (i, key) in ["open", "high", "low", "close", "volume", "turnover"]
            .into_iter()
            .enumerate()
        {
            if i < 5 && !dict.contains(key)? {
                return Ok(None);
            }
            let Some(n) = field(dict, key)? else {
                return Ok(None);
            };
            values[i] = if i == 5 && !(n.number() > 0.) {
                Number::Gap
            } else {
                n
            };
        }
        if let Some(fields) = dict.get_item("fields")? {
            let Ok(fields) = fields.downcast_exact::<PyDict>() else {
                return Ok(None);
            };
            for (i, key) in ["chip_winner_95", "chip_cost_85"].into_iter().enumerate() {
                let Some(n) = field(fields, key)? else {
                    return Ok(None);
                };
                values[6 + i] = n;
            }
        }
        let symbol = dict.get_item("symbol")?;
        let mainland = if let Some(v) = symbol {
            let Ok(s) = v.downcast_exact::<PyString>() else {
                return Ok(None);
            };
            let text = s.to_cow()?;
            if !text.is_ascii() {
                return Ok(None);
            }
            (text.starts_with("SH.") || text.starts_with("SZ."))
                && text.len() == 9
                && matches!(text.as_bytes()[3], b'0' | b'3' | b'6')
                && text.as_bytes()[4..].iter().all(u8::is_ascii_digit)
        } else {
            false
        };
        let Some(time) = field(dict, "time")? else {
            return Ok(None);
        };
        if !time.present() && dict.contains("time")? {
            return Ok(None);
        }
        rows.push(Row {
            values,
            time: time.present().then(|| time.number()),
            mainland,
        });
    }
    Ok(Some(rows))
}

#[pyclass]
pub struct TdxGraph(Graph);
#[pymethods]
impl TdxGraph {
    #[new]
    fn new(source: &[u8]) -> PyResult<Self> {
        Graph::compile(source)
            .map(Self)
            .ok_or_else(|| PyValueError::new_err("Invalid TongdaXin formula graph"))
    }
    fn indicator<'py>(
        &self,
        py: Python<'py>,
        bars: &Bound<'py, PyAny>,
        name: &Bound<'py, PyAny>,
        catalog: &Bound<'py, PyDict>,
        programs: &Bound<'py, PyDict>,
        compensated: bool,
    ) -> PyResult<Option<Bound<'py, PyDict>>> {
        let regex = py.import("re")?;
        if name.eq("FULAI")? {
            for row in bars.try_iter()? {
                let symbol = row?.call_method1("get", ("symbol", ""))?;
                if !regex
                    .call_method1("match", (r"^(SH|SZ)\.[036]\d{5}$", symbol))?
                    .is_truthy()?
                {
                    return Err(PyValueError::new_err("福来仅支持沪深A股"));
                }
            }
        }
        let Some(plan) = programs.get_item(name)? else {
            return Ok(None);
        };
        let item = catalog.as_any().get_item("indicators")?.get_item(name)?;
        let outputs = item.get_item("outputs")?.downcast_into::<PyDict>()?;
        let pattern = item.call_method1("get", ("symbolPattern",))?;
        let period = item.call_method1("get", ("period",))?;
        for row in bars.try_iter()? {
            let row = row?;
            let outside = pattern.is_truthy()?
                && row.call_method1("get", ("symbol",))?.is_truthy()?
                && !regex
                    .call_method1("fullmatch", (&pattern, row.get_item("symbol")?))?
                    .is_truthy()?;
            if outside
                || (period.is_truthy()?
                    && row.call_method1("get", ("period",))?.is_truthy()?
                    && period.ne(row.get_item("period")?)?)
            {
                let result = PyDict::new(py);
                for (label, _) in outputs.iter() {
                    result.set_item(
                        label,
                        PyList::new(py, [py.None()])?.as_any().mul(bars.len()?)?,
                    )?;
                }
                return Ok(Some(result));
            }
        }
        let result = PyDict::new(py);
        if let Ok(data) = bars.downcast_exact::<PyList>() {
            if let Some(lines) = self.calculate(py, plan.extract()?, data, compensated)? {
                for ((label, _), line) in outputs.iter().zip(lines.iter()) {
                    result.set_item(label, line)?;
                }
                return Ok(Some(result));
            }
        }
        let needed = PySet::empty(py)?;
        for (_, source) in outputs.iter() {
            needed.add(source)?;
        }
        let nodes = catalog
            .as_any()
            .get_item("nodes")?
            .downcast_into::<PyList>()?;
        let mut selected = Vec::new();
        for i in (0..nodes.len()).rev() {
            let node = nodes.get_item(i)?;
            if needed.contains(node.get_item(0)?)? {
                for arg in node.get_item(2)?.try_iter()? {
                    let arg = arg?;
                    if arg.is_instance_of::<PyString>() {
                        needed.add(arg)?;
                    }
                }
                selected.push(node);
            }
        }
        selected.reverse();
        let values = crate::tdx_compat::evaluate_graph(bars, PyList::new(py, selected)?.as_any())?;
        for (label, source) in outputs.iter() {
            let line = if source.is_instance_of::<PyString>() {
                values.as_any().get_item(source)?
            } else {
                PyList::new(py, [source])?.as_any().mul(bars.len()?)?
            };
            result.set_item(label, line)?;
        }
        Ok(Some(result))
    }
    fn calculate<'py>(
        &self,
        py: Python<'py>,
        plan: usize,
        data: &Bound<'py, PyList>,
        compensated: bool,
    ) -> PyResult<Option<Bound<'py, PyList>>> {
        let Some(rows) = rows(data)? else {
            return Ok(None);
        };
        let mode = if compensated {
            SumMode::Compensated
        } else {
            SumMode::Plain
        };
        let Some(result) = py.allow_threads(|| self.0.evaluate(plan, &rows, mode)) else {
            return Ok(None);
        };
        let output = PyList::empty(py);
        for line in result {
            let values = PyList::empty(py);
            for n in line {
                match n {
                    Number::Gap => values.append(py.None())?,
                    Number::Float(n) => values.append(n)?,
                    Number::Int(n) => values.append(n)?,
                }
            }
            output.append(values)?;
        }
        Ok(Some(output))
    }
}
