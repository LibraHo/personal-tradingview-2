use nas_market_indicators::{
    tdx::{Graph, Number, Row},
    SumMode,
};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyString},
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
