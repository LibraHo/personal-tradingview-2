use nas_market_indicators::extra::Bar;
use nas_market_indicators::{sixpulse as kernel, SumMode};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList},
};

fn pack<'py>(
    py: Python<'py>,
    names: &[&str],
    series: impl IntoIterator<Item = kernel::Series>,
    integers: usize,
) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    for (i, (name, values)) in names.iter().zip(series).enumerate() {
        if i < integers {
            out.set_item(
                name,
                values
                    .into_iter()
                    .map(|v| v.map(|n| n as i64))
                    .collect::<Vec<_>>(),
            )?;
        } else {
            out.set_item(name, values)?;
        }
    }
    Ok(out)
}
#[pyfunction]
pub fn sixpulse_lines<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyList>,
    params: &Bound<'py, PyDict>,
    compensated: bool,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let mut bars = Vec::with_capacity(rows.len());
    // Preserve arbitrary precision and overloaded Python numeric arithmetic through the legacy adapter.
    let exact_integer_limit = (1u64 << 52) as f64 / (rows.len() + 1) as f64;
    let mut integer_seed = false;
    for row in rows {
        let Ok(row) = row.downcast_exact::<PyDict>() else {
            return Ok(None);
        };
        let mut prices = [0.0; 3];
        for (i, key) in ["close", "high", "low"].iter().enumerate() {
            let Some(cell) = row.get_item(key)? else {
                return Ok(None);
            };
            let integer = cell.is_exact_instance_of::<PyInt>();
            if !integer && !cell.is_exact_instance_of::<PyFloat>() {
                return Ok(None);
            }
            let Ok(v) = cell.extract::<f64>() else {
                return Ok(None);
            };
            if !v.is_finite() || (integer && v.abs() > exact_integer_limit) {
                return Ok(None);
            }
            if bars.is_empty() && i == 0 {
                integer_seed = integer
            }
            prices[i] = v;
        }
        bars.push(Bar {
            close: prices[0],
            high: prices[1],
            low: prices[2],
            volume: 0.0,
        });
    }
    let mut periods = [0; 19];
    for (n, key) in periods.iter_mut().zip(kernel::PARAMS) {
        let Some(value) = params.get_item(key)? else {
            return Ok(None);
        };
        let Ok(period) = value.extract::<usize>() else {
            return Ok(None);
        };
        if period == 0 {
            return Ok(None);
        }
        *n = period;
    }
    let mode = if compensated {
        SumMode::Compensated
    } else {
        SumMode::Plain
    };
    let result = py.allow_threads(|| kernel::calculate(&bars, &periods, mode));
    let out = pack(py, &kernel::LINES, result, 7)?;
    if integer_seed {
        for key in ["DIFF", "DEA"] {
            out.get_item(key)?.unwrap().set_item(0, 0)?;
        }
    }
    Ok(Some(out))
}
#[pyfunction]
pub fn sixpulse_signals(
    py: Python<'_>,
    votes: Vec<kernel::Series>,
    enter: f64,
    leave: f64,
    live: bool,
) -> PyResult<Bound<'_, PyDict>> {
    if votes.is_empty() || votes.iter().any(|row| row.len() != votes[0].len()) {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "invalid vote matrix",
        ));
    }
    let result = py.allow_threads(|| kernel::signals(&votes, enter, leave, live));
    pack(py, &kernel::SIGNALS, result, 5)
}
