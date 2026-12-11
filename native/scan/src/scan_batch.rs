//! An immutable execution plan for one submitted scan snapshot and its retries.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PySet},
};
use std::collections::{HashMap, HashSet};

#[pyclass(frozen)]
pub struct ScanBatch {
    periods: Vec<String>,
    overrides: HashMap<String, Vec<String>>,
    complete: HashMap<String, HashSet<String>>,
    dependencies: Vec<String>,
    lookback: i64,
}

#[pymethods]
impl ScanBatch {
    #[new]
    fn new(
        plan: &Bound<'_, PyDict>,
        overrides: HashMap<String, Vec<String>>,
        results: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let periods = plan.as_any().get_item("periods")?.extract()?;
        let lookback = plan.get_item("lookback")?.map_or(Ok(1), |v| v.extract())?;
        let mut dependencies = Vec::new();
        for row in plan.as_any().get_item("rules")?.try_iter()? {
            let period = row?.call_method1("get", ("period",))?;
            if period.is_truthy()? {
                let name = period.extract::<String>()?;
                if !dependencies.contains(&name) {
                    dependencies.push(name)
                }
            }
        }
        let mut complete: HashMap<String, HashSet<String>> = HashMap::new();
        for row in results.try_iter()? {
            let row = row?;
            complete
                .entry(row.get_item("symbol")?.extract()?)
                .or_default()
                .insert(row.get_item("period")?.extract()?);
        }
        Ok(Self {
            periods,
            overrides,
            complete,
            dependencies,
            lookback,
        })
    }
    fn total(&self, targets: &Bound<'_, PyAny>) -> PyResult<usize> {
        let mut count = 0;
        for target in targets.try_iter()? {
            let symbol = target?.get_item("symbol")?.extract::<String>()?;
            count += self.overrides.get(&symbol).unwrap_or(&self.periods).len();
        }
        Ok(count)
    }

    fn work(&self, symbol: &str) -> (Vec<String>, Vec<String>) {
        let complete = self.complete.get(symbol);
        let remaining: Vec<_> = self
            .overrides
            .get(symbol)
            .unwrap_or(&self.periods)
            .iter()
            .filter(|p| !complete.is_some_and(|c| c.contains(*p)))
            .cloned()
            .collect();
        let mut needed = Vec::new();
        if !remaining.is_empty() {
            for name in remaining.iter().chain(&self.dependencies) {
                if !needed.contains(name) {
                    needed.push(name.clone())
                }
            }
        }
        (remaining, needed)
    }

    fn check_inputs(&self, period: &str, errors: &Bound<'_, PyDict>) -> PyResult<()> {
        let mut failures = Vec::new();
        for (key, value) in errors.iter() {
            let name = key.extract::<String>()?;
            if name == period || self.dependencies.contains(&name) {
                failures.push(format!("{name}: {}", value.extract::<String>()?));
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(PyValueError::new_err(failures.join("; ")))
        }
    }

    fn project<'py>(
        &self,
        py: Python<'py>,
        row: &Bound<'py, PyDict>,
        values: &Bound<'py, PyList>,
        data: &Bound<'py, PyDict>,
        period: &str,
        clock: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let n = values.len();
        let start = if self.lookback > 0 {
            n.saturating_sub(self.lookback as usize)
        } else {
            self.lookback.unsigned_abs().min(n as u64) as usize
        };
        let mut chosen = None;
        for i in (start..n).rev() {
            let value = values.get_item(i)?;
            if value.get_item("match")?.is_truthy()? {
                chosen = Some(value);
                break;
            }
        }
        let value = match chosen {
            Some(value) => value,
            None if n > 0 => values.get_item(n - 1)?,
            None => {
                let empty = PyDict::new(py);
                empty.set_item("match", false)?;
                empty.set_item("valid", false)?;
                empty.set_item("checks", PyList::empty(py))?;
                empty.set_item("note", "所选时段尚无符合时间要求的 K 线")?;
                empty.into_any()
            }
        };
        // Construct the same Python set for stable provider and clock lookup order,
        // including dependencies that are also the decision period.
        let required = PySet::empty(py)?;
        required.add(period)?;
        for other in &self.dependencies {
            required.add(other)?
        }
        let providers = PySet::empty(py)?;
        for key in required.iter() {
            for bar in data.as_any().get_item(key)?.try_iter()? {
                let bar = bar?;
                let tag = if let Ok(dict) = bar.downcast_exact::<PyDict>() {
                    dict.get_item("provider")?
                } else {
                    Some(bar.call_method1("get", ("provider",))?)
                };
                if let Some(tag) = tag {
                    if tag.is_truthy()? {
                        providers.add(tag)?
                    }
                }
            }
        }
        let ordered = py
            .import("builtins")?
            .call_method1("sorted", (providers,))?;
        let last = data.as_any().get_item(period)?.get_item(-1)?;
        let source = last.call_method1("get", ("provider", "nas_cache"))?;
        let adjustment = last.call_method1("get", ("adjustment",))?;
        let stamp = last.get_item("time")?;
        let detected = clock.call0()?;
        row.call_method1("update", (&value,))?;
        row.set_item(
            "status",
            if value.get_item("match")?.is_truthy()? {
                "matched"
            } else {
                "unmatched"
            },
        )?;
        row.set_item("source", source)?;
        row.set_item("bar_providers", ordered)?;
        row.set_item("adjustment", adjustment)?;
        row.set_item("data_time", stamp)?;
        row.set_item("detected_at", detected)?;
        let mut earliest: Option<Bound<'py, PyAny>> = None;
        for key in required.iter() {
            let bars = data.as_any().get_item(key)?;
            let now: f64 = clock.call0()?.extract()?;
            let fallback = (now.div_euclid(60.) as i64) * 60 + 60;
            let expiry = py
                .import("builtins")?
                .call_method1("getattr", (bars, "valid_until", fallback))?;
            if match earliest.as_ref() {
                None => true,
                Some(previous) => expiry.lt(previous)?,
            } {
                earliest = Some(expiry)
            }
        }
        Ok(earliest.unwrap())
    }
}
