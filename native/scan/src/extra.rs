use nas_market_indicators::{
    extra::{self, Bar, Indicator, Point},
    SumMode,
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList},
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
        false,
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

fn read_bars(
    rows: &Bound<'_, PyList>,
    need_volume: bool,
    allow_integer_volume: bool,
) -> PyResult<Option<Vec<Bar>>> {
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
        let mut volume = float("volume")?;
        if volume.is_none() && need_volume && allow_integer_volume {
            volume = dict
                .get_item("volume")?
                .and_then(|v| v.downcast_exact::<PyInt>().ok()?.extract::<i64>().ok())
                .filter(|v| v.unsigned_abs() <= (1 << 53))
                .map(|v| v as f64);
        }
        let volume = match volume {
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
pub fn advanced_indicator<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyList>,
    name: &str,
    fields: [f64; 13],
    compensated: bool,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    use nas_market_indicators::advanced::{calculate, Indicator, Params};
    let Some(&(_, indicator)) = Indicator::ALL.iter().find(|(label, _)| *label == name) else {
        return Ok(None);
    };
    let Some(params) = Params::from_fields(fields) else {
        return Ok(None);
    };
    let Some(bars) = read_bars(rows, indicator.volume(), true)? else {
        return Ok(None);
    };
    let mut opens = Vec::new();
    if indicator == Indicator::Bop {
        for row in rows {
            let open = row
                .downcast_exact::<PyDict>()?
                .get_item("open")?
                .and_then(|v| {
                    v.downcast_exact::<PyFloat>()
                        .ok()
                        .map(PyFloatMethods::value)
                });
            let Some(value) = open.filter(|v| v.is_finite()) else {
                return Ok(None);
            };
            opens.push(value);
        }
    }
    let mode = if compensated {
        SumMode::Compensated
    } else {
        SumMode::Plain
    };
    let Some(lines) = py.allow_threads(|| {
        calculate(&bars, &opens, indicator, params, mode, |v| {
            v.powf(std::hint::black_box(2.))
        })
    }) else {
        return Ok(None);
    };
    if lines.iter().any(|line| {
        line.1
            .iter()
            .any(|p| matches!(p, Point::Number(x) if !x.is_finite()))
    }) {
        return Ok(None);
    }
    pack(py, lines).map(Some)
}

#[pyfunction]
#[pyo3(signature=(rows, fast, slow, signal, valid, buffer, histogram=None))]
pub fn msigm8<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyList>,
    fast: usize,
    slow: usize,
    signal: usize,
    valid: usize,
    buffer: f64,
    histogram: Option<&Bound<'py, PyList>>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let Some(bars) = read_bars(rows, false, false)? else {
        return Ok(None);
    };
    let result = if let Some(histogram) = histogram {
        if histogram.len() != bars.len() {
            return Ok(None);
        }
        let mut hist = Vec::with_capacity(bars.len());
        for item in histogram {
            let Ok(v) = item.downcast_exact::<PyFloat>() else {
                return Ok(None);
            };
            hist.push(v.value());
        }
        py.allow_threads(|| nas_market_indicators::msigm8::signals(&bars, &hist, valid, buffer))
    } else {
        py.allow_threads(|| {
            nas_market_indicators::msigm8::calculate(&bars, fast, slow, signal, valid, buffer)
        })
    };
    result.map(|lines| pack(py, lines)).transpose()
}

#[pyfunction]
pub fn vwap(
    py: Python<'_>,
    rows: &Bound<'_, PyList>,
    resets: Vec<u8>,
) -> PyResult<Option<Vec<Option<f64>>>> {
    let Some(bars) = read_bars(rows, true, true)? else {
        return Ok(None);
    };
    if resets.len() != bars.len() {
        return Ok(None);
    }
    // Python accumulates consecutive integer volumes exactly before the division.
    // Outside this bound defer to its unbounded integer arithmetic.
    let limit = (1u64 << 53) as f64 / bars.len().max(1) as f64;
    if bars.iter().any(|b| b.volume.abs() > limit) {
        return Ok(None);
    }
    Ok(Some(py.allow_threads(|| {
        nas_market_indicators::averages::vwap(&bars, &resets, false)
    })))
}

#[pyfunction]
pub fn directional<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyList>,
    dmi: bool,
    period: f64,
    multiplier: f64,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let Some(bars) = read_bars(rows, false, false)? else {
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
                Point::Integer(n) => values.append(n)?,
            }
        }
        out.set_item(line.0, values)?;
    }
    Ok(out)
}
