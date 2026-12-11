use crate::{comparison_number, Comparison};
use pyo3::{
    exceptions::{PyKeyError, PyValueError},
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyString},
};

fn ends_at<'py>(bar: &Bound<'py, PyAny>, duration: i64) -> PyResult<Bound<'py, PyAny>> {
    let end_label = bar.call_method1("get", ("bar_label",))?.eq("end")?;
    let time = bar.get_item("time")?;
    if end_label {
        Ok(time)
    } else {
        time.add(duration)
    }
}

#[pyfunction]
pub fn strategy_closed<'py>(
    bars: &Bound<'py, PyAny>,
    duration: i64,
    now: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let closed = PyList::empty(bars.py());
    for bar in bars.try_iter()? {
        let bar = bar?;
        if ends_at(&bar, duration)?.add(3)?.le(now)? {
            closed.append(bar)?;
        }
    }
    Ok(closed)
}

struct Signals<'a, 'py> {
    config: &'a Bound<'py, PyAny>,
    closed: &'a Bound<'py, PyAny>,
    lines: &'a Bound<'py, PyDict>,
    evidence: Bound<'py, PyDict>,
    check_inputs: &'a Bound<'py, PyAny>,
}

impl<'py> Signals<'_, 'py> {
    fn value(&self, key: &Bound<'py, PyAny>, i: isize) -> PyResult<Bound<'py, PyAny>> {
        if key.is_instance_of::<PyInt>() || key.is_instance_of::<PyFloat>() {
            return Ok(key.clone());
        }
        let line = self
            .lines
            .get_item(key)?
            .ok_or_else(|| PyValueError::new_err(format!("找不到指标输出线：{}", key)))?;
        line.get_item(i)
    }

    fn test(&self, rule: &Bound<'py, PyAny>) -> PyResult<bool> {
        let left = rule.get_item("left")?;
        let right = rule.get_item("right")?;
        if left.eq("volume")? || right.eq("volume")? {
            self.check_inputs
                .call1((self.closed, "策略", vec!["volume"]))?;
        }
        let a = self.value(&left, -1)?;
        let b = self.value(&right, -1)?;
        self.evidence.set_item(&left, &a)?;
        if right.is_instance_of::<PyString>() {
            self.evidence.set_item(&right, &b)?;
        }
        if a.is_none() || b.is_none() {
            return Ok(false);
        }
        let op: String = rule.get_item("op")?.extract()?;
        let pair = comparison_number(&a).zip(comparison_number(&b));
        if op.starts_with("cross_") {
            if !self
                .config
                .call_method1("get", ("cross_session",))?
                .is_truthy()?
            {
                let date = |i: isize| {
                    self.closed
                        .get_item(i)?
                        .call_method1("get", ("session_date",))
                };
                if date(-1)?.ne(date(-2)?)? {
                    return Ok(false);
                }
            }
            let pa = self.value(&left, -2)?;
            let pb = self.value(&right, -2)?;
            if pa.is_none() || pb.is_none() {
                return Ok(false);
            }
            let above = op == "cross_above";
            if let (Some(current), Some(previous)) =
                (pair, comparison_number(&pa).zip(comparison_number(&pb)))
            {
                let comparison = if above {
                    Comparison::CrossAbove
                } else {
                    Comparison::CrossBelow
                };
                return Ok(comparison.evaluate(Some(current), Some(previous)) == Some(true));
            }
            return if above {
                Ok(pa.le(&pb)? && a.gt(&b)?)
            } else {
                Ok(pa.ge(&pb)? && a.lt(&b)?)
            };
        }
        if let Some(current) = pair {
            let comparison = match op.as_str() {
                "gt" | "gte" | "lt" | "lte" | "eq" => Comparison::parse(&op)?,
                _ => return Err(PyKeyError::new_err(op)),
            };
            return Ok(comparison.evaluate(Some(current), None) == Some(true));
        }
        // Keep V1's rich comparisons for arbitrary-precision integers and custom indicator values.
        let checks = [a.gt(&b)?, a.ge(&b)?, a.lt(&b)?, a.le(&b)?, a.eq(&b)?];
        let index = ["gt", "gte", "lt", "lte", "eq"]
            .iter()
            .position(|k| *k == op);
        index
            .map(|i| checks[i])
            .ok_or_else(|| PyKeyError::new_err(op))
    }

    fn group(&self, side: &str) -> PyResult<bool> {
        let group = self.config.get_item(side)?;
        let mut count = 0;
        let mut matches = 0;
        for rule in group.get_item("conditions")?.try_iter()? {
            matches += usize::from(self.test(&rule?)?);
            count += 1;
        }
        Ok(count > 0
            && if group.call_method1("get", ("join", "all"))?.eq("all")? {
                matches == count
            } else {
                matches > 0
            })
    }
}

#[pyfunction]
pub fn strategy_signal<'py>(
    config: &Bound<'py, PyAny>,
    closed: &Bound<'py, PyAny>,
    series: &Bound<'py, PyDict>,
    check_inputs: &Bound<'py, PyAny>,
    duration: i64,
) -> PyResult<Bound<'py, PyDict>> {
    let py = series.py();
    let signals = Signals {
        config,
        closed,
        lines: series,
        evidence: PyDict::new(py),
        check_inputs,
    };
    let result = PyDict::new(py);
    for side in ["buy", "sell"] {
        result.set_item(side, signals.group(side)?)?;
    }
    let last = closed.get_item(-1)?;
    result.set_item("bar_time", last.get_item("time")?)?;
    result.set_item("bar_end", ends_at(&last, duration)?)?;
    result.set_item("close", last.get_item("close")?)?;
    result.set_item("closed_count", closed.len()?)?;
    result.set_item("series", series.keys())?;
    let latest = PyDict::new(py);
    for (name, line) in series.iter() {
        latest.set_item(name, line.get_item(-1)?)?;
    }
    result.set_item("latest_values", latest)?;
    result.set_item("evidence", signals.evidence)?;
    Ok(result)
}

#[pyfunction]
#[pyo3(signature=(config, bars, now=None, python_runner=None))]
pub fn strategy_evaluate<'py>(
    py: Python<'py>,
    config: &Bound<'py, PyAny>,
    bars: &Bound<'py, PyAny>,
    now: Option<&Bound<'py, PyAny>>,
    python_runner: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyDict>> {
    let api = py.import("app.strategy_rules")?;
    let now = match now {
        Some(time) => time.clone(),
        None => py.import("time")?.call_method0("time")?,
    };
    let duration = api
        .getattr("PERIOD_SECONDS")?
        .get_item(config.get_item("period")?)?
        .extract()?;
    let closed = strategy_closed(bars, duration, &now)?;
    if closed.len() < 2 {
        return Err(PyValueError::new_err(
            "至少需要两根已完成 K 线；等待收线或加载更多历史",
        ));
    }
    let series = PyDict::new(py);
    for field in ["close", "open", "high", "low", "volume"] {
        let column = PyList::empty(py);
        for bar in closed.iter() {
            column.append(bar.get_item(field)?)?;
        }
        series.set_item(field, column)?;
    }
    for source in config.get_item("sources")?.try_iter()? {
        let source = source?;
        let params = source.call_method1("get", ("params", PyDict::new(py)))?;
        let name = source.get_item("name")?;
        let values = if name.eq("PYTHON")? {
            let runner =
                python_runner.ok_or_else(|| PyValueError::new_err("Python 计算器不可用"))?;
            runner
                .call1((
                    params.get_item("code")?,
                    &closed,
                    params.call_method1("get", ("inputs", PyDict::new(py)))?,
                ))?
                .get_item("values")?
        } else {
            api.getattr("calculate")?.call1((
                &closed,
                name,
                &params,
                params.call_method1("get", ("reset", "session"))?,
            ))?
        };
        for entry in values.call_method0("items")?.try_iter()? {
            let pair = entry?;
            let key = source.get_item("id")?.add(":")?.add(pair.get_item(0)?)?;
            series.set_item(key, pair.get_item(1)?)?;
        }
    }
    strategy_signal(
        config,
        closed.as_any(),
        &series,
        &api.getattr("check_inputs")?,
        duration,
    )
}
