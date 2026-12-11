use nas_market_indicators::{
    extra::{self, Bar, Indicator, Point},
    SumMode,
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyList},
};

#[pyfunction]
pub fn extra_indicator<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyList>,
    name: &str,
    n: usize,
    k: usize,
    d: usize,
    compensated: bool,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let Some(&(_, indicator)) = Indicator::ALL.iter().find(|(label, _)| *label == name) else {
        return Ok(None);
    };
    if [n, k, d].iter().any(|&v| !(1..=2000).contains(&v)) {
        return Ok(None);
    }
    let Some(bars) = read_bars(
        rows,
        matches!(indicator, Indicator::Cmf | Indicator::Vwma | Indicator::Obv),
    )?
    else {
        return Ok(None);
    };
    let mode = if compensated {
        SumMode::Compensated
    } else {
        SumMode::Plain
    };
    let lines = py.allow_threads(|| extra::calculate(&bars, indicator, n, k, d, mode));
    pack(py, lines).map(Some)
}

fn read_bars(rows: &Bound<'_, PyList>, need_volume: bool) -> PyResult<Option<Vec<Bar>>> {
    let mut bars = Vec::with_capacity(rows.len());
    for row in rows {
        let Ok(dict) = row.downcast_exact::<PyDict>() else {
            return Ok(None);
        };
        let float = |field| -> PyResult<Option<f64>> {
            Ok(dict
                .get_item(field)?
                .and_then(|v| {
                    v.downcast_exact::<PyFloat>()
                        .ok()
                        .map(PyFloatMethods::value)
                })
                .filter(|n| n.is_finite()))
        };
        let Some(close) = float("close")? else {
            return Ok(None);
        };
        let (Some(high), Some(low)) = (float("high")?, float("low")?) else {
            return Ok(None);
        };
        let volume = match float("volume")? {
            Some(v) => v,
            None if need_volume => return Ok(None),
            None => 0.0,
        };
        bars.push(Bar {
            close,
            high,
            low,
            volume,
        });
    }
    Ok(Some(bars))
}

#[pyfunction]
pub fn directional<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyList>,
    dmi: bool,
    period: f64,
    multiplier: f64,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let Some(bars) = read_bars(rows, false)? else {
        return Ok(None);
    };
    let lines = py.allow_threads(|| {
        nas_market_indicators::directional::calculate(
            &bars,
            dmi,
            period,
            multiplier,
            nas_market_indicators::EmaFormula::Weighted,
        )
    });
    pack(py, lines).map(Some)
}

pub(super) fn pack(py: Python<'_>, lines: Vec<extra::Line>) -> PyResult<Bound<'_, PyDict>> {
    let out = PyDict::new(py);
    for line in lines {
        let values = PyList::empty(py);
        for point in line.1 {
            match point {
                Point::Gap => values.append(py.None())?,
                Point::Number(v) => values.append(v)?,
                Point::IntegerZero => values.append(0)?,
            }
        }
        out.set_item(line.0, values)?;
    }
    Ok(out)
}
