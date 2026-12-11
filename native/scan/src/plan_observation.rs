//! Intraday and daily trading-plan observations. Quotes retain their original scalar
//! types, including integer prices. No order placement or account access is involved.
use pyo3::{
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString},
};

fn number(v: &Bound<'_, PyAny>) -> bool {
    v.is_exact_instance_of::<PyFloat>()
        || v.is_exact_instance_of::<PyInt>()
        || v.is_exact_instance_of::<PyBool>()
}

fn change<'py>(
    start: &Bound<'py, PyAny>,
    finish: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    if start.is_none() || finish.is_none() {
        Ok(start.py().None().into_bound(start.py()))
    } else {
        finish.sub(start)?.call_method1("__round__", (8,))
    }
}

type Prices<'py> = [Bound<'py, PyAny>; 3];

fn prices<'py>(candle: &Bound<'py, PyAny>, intraday: bool) -> PyResult<Option<Prices<'py>>> {
    if intraday && !candle.is_truthy()? {
        return Ok(None);
    }
    let low = candle.get_item("low")?;
    let high = candle.get_item("high")?;
    let close = candle.get_item("close")?;
    if intraday {
        for v in [&high, &low, &close] {
            if !number(v) || !v.extract::<f64>()?.is_finite() || !v.gt(0)? {
                return Ok(None);
            }
        }
        if !low.le(&close)? || !close.le(&high)? {
            return Ok(None);
        }
    }
    Ok(Some([low, high, close]))
}

type Outcome<'py> = (
    Prices<'py>,
    Bound<'py, PyAny>,
    Option<bool>,
    Option<bool>,
    Option<&'static str>,
);

#[pyfunction]
#[pyo3(signature=(candle,side,full,stop,finish,target,dynamic,intraday))]
#[allow(clippy::too_many_arguments)]
pub fn plan_outcome<'py>(
    candle: &Bound<'py, PyAny>,
    side: &str,
    full: bool,
    stop: &Bound<'py, PyAny>,
    finish: &Bound<'py, PyAny>,
    target: &Bound<'py, PyAny>,
    dynamic: bool,
    intraday: bool,
) -> PyResult<Option<Outcome<'py>>> {
    if [stop, finish, target]
        .iter()
        .any(|v| !v.is_none() && !number(v))
    {
        return Ok(None);
    }
    if !candle.is_none() {
        let Ok(dict) = candle.downcast_exact::<PyDict>() else {
            return Ok(None);
        };
        // For malformed records leave V1's per-field error order intact.
        for key in ["high", "low", "close"] {
            match dict.get_item(key)? {
                Some(v) if number(&v) || v.is_none() => (),
                _ => return Ok(None),
            }
        }
    } else if !intraday {
        return Ok(None);
    }
    let found = prices(candle, intraday)?;
    let mut stop_hit = None;
    let mut profit_hit = None;
    let error = if found.is_none() {
        Some("缺少已收盘的有效行情")
    } else if intraday && dynamic && (finish.is_none() || (full && stop.is_none())) {
        Some("跟随点位数据不足")
    } else {
        None
    };
    if let Some([low, high, _]) = &found {
        if full && !stop.is_none() {
            stop_hit = Some(if side == "BUY" {
                low.le(stop)?
            } else {
                high.ge(stop)?
            });
        }
        if full && !target.is_none() {
            profit_hit = Some(if side == "BUY" {
                high.ge(target)?
            } else {
                low.le(target)?
            });
        }
    }
    let py = candle.py();
    let result = found.unwrap_or_else(|| std::array::from_fn(|_| py.None().into_bound(py)));
    Ok(Some((
        result,
        change(stop, finish)?,
        stop_hit,
        profit_hit,
        error,
    )))
}

#[derive(Default)]
struct Hits {
    yes: bool,
    unknown: bool,
}

impl Hits {
    fn add(&mut self, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.yes |= value.eq(true)?;
        self.unknown |= value.is_none();
        Ok(())
    }
    fn value(&self) -> Option<bool> {
        if self.yes {
            Some(true)
        } else if self.unknown {
            None
        } else {
            Some(false)
        }
    }
}

#[pyfunction]
pub fn plan_summary<'py>(rows: &Bound<'py, PyList>) -> PyResult<Option<Bound<'py, PyDict>>> {
    if rows.is_empty() {
        return Ok(None);
    }
    let mut sorted = Vec::with_capacity(rows.len());
    for r in rows.iter() {
        let Ok(row) = r.downcast_into_exact::<PyDict>() else {
            return Ok(None);
        };
        let Some(stamp) = row
            .get_item("close_time")?
            .and_then(|v| v.downcast_exact::<PyInt>().ok()?.extract::<i64>().ok())
        else {
            return Ok(None);
        };
        // The reference sorts even when a later field is missing. Return before
        // sorting here so it can also reproduce errors in legacy or partial records.
        for key in [
            "open_stop",
            "close_stop",
            "close",
            "high",
            "low",
            "stop_hit",
            "profit_hit",
            "full_session",
            "error",
        ] {
            let Some(v) = row.get_item(key)? else {
                return Ok(None);
            };
            if !v.is_none() && !number(&v) && !v.is_exact_instance_of::<PyString>() {
                return Ok(None);
            }
        }
        sorted.push((stamp, row));
    }
    sorted.sort_by_key(|r| r.0);
    for (i, (_, row)) in sorted.iter().enumerate() {
        rows.set_item(i, row)?;
    }
    let first = &sorted[0].1;
    let last = &sorted[sorted.len() - 1].1;
    let output = last.copy()?;
    let mut stop = Hits::default();
    let mut profit = Hits::default();
    let (mut high, mut low): (Option<Bound<PyAny>>, Option<Bound<PyAny>>) = (None, None);
    let mut incomplete = 0;
    let mut full = true;
    for (_, row) in &sorted {
        let row = row.as_any();
        incomplete += usize::from(row.get_item("error")?.is_truthy()?);
        full &= row.get_item("full_session")?.is_truthy()?;
        stop.add(&row.get_item("stop_hit")?)?;
        profit.add(&row.get_item("profit_hit")?)?;
        if !row.get_item("close")?.is_none() {
            let h = row.get_item("high")?;
            if match &high {
                None => true,
                Some(x) => h.gt(x)?,
            } {
                high = Some(h);
            }
            let l = row.get_item("low")?;
            if match &low {
                None => true,
                Some(x) => l.lt(x)?,
            } {
                low = Some(l);
            }
        }
    }
    let start = first.as_any().get_item("open_stop")?;
    output.set_item("bar_count", sorted.len())?;
    output.set_item("incomplete_count", incomplete)?;
    output.set_item("full_session", full)?;
    output.set_item("stop_hit", stop.value())?;
    output.set_item("profit_hit", profit.value())?;
    output.set_item("open_stop", &start)?;
    output.set_item(
        "change",
        change(&start, &last.as_any().get_item("close_stop")?)?,
    )?;
    output.set_item("high", high)?;
    output.set_item("low", low)?;
    Ok(Some(output))
}
