use nas_market_indicators::macd_events::{divergences, structure};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList},
};

fn number(value: &Bound<'_, PyAny>) -> Option<f64> {
    if value.is_none() {
        return Some(f64::NAN);
    }
    if let Ok(value) = value.downcast_exact::<PyFloat>() {
        return Some(value.value());
    }
    if let Ok(value) = value.downcast_exact::<PyInt>() {
        let n = value.extract::<i64>().ok()?;
        return (n.unsigned_abs() <= 1u64 << 53).then_some(n as f64);
    }
    None
}

#[pyfunction]
#[pyo3(signature=(bars,dif,hist=None,round_dif=None))]
pub fn macd_wave_events(
    py: Python<'_>,
    bars: &Bound<'_, PyList>,
    dif: &Bound<'_, PyList>,
    hist: Option<&Bound<'_, PyList>>,
    round_dif: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<Vec<(u32, u32, u32)>>> {
    let n = bars
        .len()
        .min(dif.len())
        .min(hist.map_or(usize::MAX, |h| h.len()));
    let mut rows = Vec::with_capacity(n);
    for i in 0..n {
        let bar = bars.get_item(i)?;
        let Ok(bar) = bar.downcast_exact::<PyDict>() else {
            return Ok(None);
        };
        let lookup = |key: &str| -> PyResult<Option<f64>> {
            Ok(bar.get_item(key)?.and_then(|v| number(&v)))
        };
        let raw = dif.get_item(i)?;
        let Some(d) = number(&raw) else {
            return Ok(None);
        };
        if let Some(hist) = hist {
            let (Some(c), Some(h)) = (lookup("close")?, number(&hist.get_item(i)?)) else {
                return Ok(None);
            };
            if c.is_finite() && h.is_finite() && d.is_finite() {
                let Some(round) = round_dif else {
                    return Ok(None);
                };
                rows.push([c, h, round.call1((raw,))?.extract::<f64>()?]);
            } else {
                rows.push([f64::NAN; 3]);
            }
        } else {
            let (Some(h), Some(l)) = (lookup("high")?, lookup("low")?) else {
                return Ok(None);
            };
            rows.push([h, l, d]);
        }
    }
    let wave = hist.is_some();
    let events = py.allow_threads(|| {
        if wave {
            structure(&rows)
        } else {
            divergences(&rows)
        }
    });
    Ok(Some(
        events
            .into_iter()
            .map(|e| (e.index, e.side, e.kind))
            .collect(),
    ))
}
