mod calendar;
mod history;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyFloat, PyInt, PyList};

fn window_average(window: &[Option<f64>], period: f64, compensated: bool) -> Option<f64> {
    let mut sum: f64 = 0.0;
    let mut correction: f64 = 0.0;
    for &value in window {
        let value = value?;
        let next = sum + value;
        // CPython 3.12 uses Neumaier summation for exact float objects.
        // Match its operation order so a rounding change cannot flip a signal.
        if compensated {
            correction += if sum.abs() >= value.abs() {
                (sum - next) + value
            } else {
                (value - next) + sum
            };
        }
        sum = next;
    }
    if correction != 0.0 && correction.is_finite() {
        sum += correction;
    }
    Some(sum / period)
}

#[pyfunction]
fn sma(
    py: Python<'_>,
    values: &Bound<'_, PyList>,
    period: usize,
    compensated: bool,
) -> Option<Vec<Option<f64>>> {
    if period == 0 {
        return None;
    }
    let mut series = Vec::with_capacity(values.len());
    for value in values.iter() {
        if value.is_none() {
            series.push(None);
        } else {
            // Let Python handle integers, custom numeric objects, and non-finite data.
            let number = value.downcast_exact::<PyFloat>().ok()?.value();
            if !number.is_finite() {
                return None;
            }
            series.push(Some(number));
        }
    }
    let result = py.allow_threads(move || {
        let mut output = vec![None; series.len()];
        for (window, slot) in series
            .windows(period)
            .zip(output.iter_mut().skip(period - 1))
        {
            *slot = window_average(window, period as f64, compensated);
        }
        output
    });
    Some(result)
}

enum Comparison {
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Equal,
    CrossAbove,
    CrossBelow,
    Reach,
    Fall,
    EnterEqual,
    RiseEqual,
    FallEqual,
}

impl Comparison {
    fn parse(operator: &str) -> PyResult<Self> {
        Ok(match operator {
            "gt" => Self::Greater,
            "gte" => Self::GreaterOrEqual,
            "lt" => Self::Less,
            "lte" => Self::LessOrEqual,
            "eq" => Self::Equal,
            "cross_above" => Self::CrossAbove,
            "cross_below" => Self::CrossBelow,
            "reach" => Self::Reach,
            "fall" => Self::Fall,
            "enter_eq" => Self::EnterEqual,
            "rise_eq" => Self::RiseEqual,
            "fall_eq" => Self::FallEqual,
            _ => return Err(PyValueError::new_err("unknown scan comparison")),
        })
    }

    fn evaluate(&self, current: Option<(f64, f64)>, previous: Option<(f64, f64)>) -> Option<bool> {
        let (left, right) = current?;
        Some(match self {
            Self::Greater => left > right,
            Self::GreaterOrEqual => left >= right,
            Self::Less => left < right,
            Self::LessOrEqual => left <= right,
            Self::Equal => left == right,
            transition => {
                let (prior_left, prior_right) = previous?;
                match transition {
                    Self::CrossAbove => prior_left <= prior_right && left > right,
                    Self::CrossBelow => prior_left >= prior_right && left < right,
                    Self::Reach => prior_left < prior_right && left >= right,
                    Self::Fall => prior_left > prior_right && left <= right,
                    Self::EnterEqual => prior_left != prior_right && left == right,
                    Self::RiseEqual => prior_left < prior_right && left == right,
                    Self::FallEqual => prior_left > prior_right && left == right,
                    _ => unreachable!("level comparisons do not need a previous pair"),
                }
            }
        })
    }
}

fn comparison_values(series: &Bound<'_, PyList>) -> Option<Vec<Option<f64>>> {
    series
        .iter()
        .map(|value| {
            if value.is_none() {
                Some(None)
            } else if let Ok(number) = value.downcast_exact::<PyFloat>() {
                Some(Some(number.value()))
            } else {
                const MAX_EXACT: u64 = 1 << 53;
                let number: i64 = value.downcast_exact::<PyInt>().ok()?.extract().ok()?;
                (number.unsigned_abs() <= MAX_EXACT).then_some(Some(number as f64))
            }
        })
        .collect()
}

#[pyfunction]
fn compare_series(
    py: Python<'_>,
    left: &Bound<'_, PyList>,
    right: &Bound<'_, PyList>,
    operator: &str,
) -> PyResult<Option<Vec<Option<bool>>>> {
    let operator = Comparison::parse(operator)?;
    let Some(left) = comparison_values(left) else {
        return Ok(None);
    };
    let Some(right) = comparison_values(right) else {
        return Ok(None);
    };
    if left.len() != right.len() {
        return Ok(None);
    }
    Ok(Some(py.allow_threads(move || {
        let mut previous = None;
        left.into_iter()
            .zip(right)
            .map(|(left, right)| {
                let current = left.zip(right);
                let matched = operator.evaluate(current, previous);
                previous = current;
                matched
            })
            .collect()
    })))
}

#[pymodule]
fn nasmarket_scan_native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(calendar::session_fields, module)?)?;
    module.add_function(wrap_pyfunction!(calendar::annotate_bars, module)?)?;
    module.add_function(wrap_pyfunction!(history::bind_sqlite, module)?)?;
    module.add_function(wrap_pyfunction!(history::read_history, module)?)?;
    module.add_function(wrap_pyfunction!(sma, module)?)?;
    module.add_function(wrap_pyfunction!(compare_series, module)?)
}
