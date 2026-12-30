//! An immutable execution plan for one submitted scan snapshot and its retries.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PySet},
};
use std::collections::{HashMap, HashSet};

/// Only transient price-feed throttling is retryable. In particular a
/// permission failure, short history or a broken quota directory is final.
#[pyfunction]
pub fn scan_throttle_delay(message: &str) -> Option<u32> {
    if let Some((_, tail)) = message.split_once("本地行情限频，请在 ") {
        let (seconds, _) = tail.split_once(" 秒后再试")?;
        return Some(seconds.parse::<u32>().ok()?.clamp(1, 32));
    }
    let text = message.to_ascii_lowercase();
    ["请求过于频繁", "请求太频繁", "请求频率过高", "请求频率超限", "請求過於頻繁",
     "请求过快", "too many requests", "too frequent", "rate limit exceeded"]
        .iter().any(|term| text.contains(term)).then_some(4)
}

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

    fn retry_inputs(&self, period: String) -> Vec<String> {
        let mut inputs = vec![period];
        for name in &self.dependencies {
            if !inputs.contains(name) {
                inputs.push(name.clone());
            }
        }
        inputs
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

    pub(crate) fn project<'py>(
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

/// Resolve the terminal state using the current monitor at the time of settlement.
#[pyfunction]
pub fn scan_job_settle(
    service: &Bound<'_, PyAny>,
    job: &Bound<'_, PyDict>,
    monitor: &Bound<'_, PyAny>,
    triggered: &Bound<'_, PyAny>,
    clock: &Bound<'_, PyAny>,
    validity: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let j = job.as_any();
    let incomplete = monitor.is_truthy()?
        && !triggered.is_truthy()?
        && j.get_item("done")?.lt(j.get_item("total")?)?;
    let status = if incomplete {
        let latest = service.call_method1("get", ("monitors", monitor.get_item("id")?))?;
        let expired = validity.call1((latest, clock.call0()?))?.eq("expired")?;
        job.set_item(
            "error",
            if expired {
                "监控已到期，本次检查结束"
            } else {
                "已离开监控时段，剩余标的将在下个时段重新检查"
            },
        )?;
        if j.get_item("done")?.is_truthy()? {
            "partial"
        } else {
            "cancelled"
        }
    } else if j.get_item("failures")?.is_truthy()? {
        "partial"
    } else {
        "completed"
    };
    let finished = clock.call0()?;
    job.set_item("status", status)?;
    job.set_item("phase", "finished")?;
    job.set_item("finished", finished)?;
    job.set_item("current_symbol", job.py().None())?;
    job.set_item("current_period", job.py().None())?;
    service.call_method1("put", ("jobs", job))?;
    Ok(())
}

/// Re-read committed control state before acknowledging cancellation or a job error.
#[pyfunction]
pub fn scan_job_abort(
    service: &Bound<'_, PyAny>,
    job: &Bound<'_, PyAny>,
    cancelled: bool,
    error: &Bound<'_, PyAny>,
    clock: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let current = service.call_method1("get", ("jobs", job.get_item("id")?))?;
    let status = current.get_item("status")?;
    if status.eq("pausing")? || status.eq("cancelling")? {
        service.call_method1("halt_requested", (current,))?;
        return Ok(());
    }
    if cancelled && (status.eq("queued")? || status.eq("paused")? || status.eq("cancelled")?) {
        return Ok(());
    }
    let finished = clock.call0()?;
    let changes = PyDict::new(job.py());
    let phase = if cancelled { "interrupted" } else { "failed" };
    changes.set_item("status", phase)?;
    changes.set_item("phase", phase)?;
    changes.set_item("finished", finished)?;
    if cancelled {
        changes.set_item("recoverable", true)?;
        changes.set_item("error", "服务关闭；可继续完成剩余标的")?;
    } else {
        changes.set_item("error", error.str()?)?
    }
    current.call_method1("update", (changes,))?;
    service.call_method1("put", ("jobs", current))?;
    Ok(())
}

/// The last row is committed before a once-only signal marks the scan as stopped.
#[pyfunction]
pub fn scan_job_save_row(
    service: &Bound<'_, PyAny>,
    job: &Bound<'_, PyDict>,
    row: &Bound<'_, PyDict>,
    triggered: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    let j = job.as_any();
    j.get_item("results")?.call_method1("append", (row,))?;
    job.set_item("done", j.get_item("done")?.add(1)?)?;
    let matched = row.as_any().get_item("status")?.eq("matched")?;
    job.set_item(
        "matched_count",
        j.call_method1("get", ("matched_count", 0))?
            .add(i32::from(matched))?,
    )?;
    service.call_method1("save_progress", (job, row))?;
    let stopped = triggered.is_truthy()?;
    if stopped {
        job.set_item("stop_reason", "once_triggered")?
    }
    Ok(stopped)
}

/// Source and candle timing are part of the saved plan's resumability contract.
#[pyfunction]
pub fn scan_job_start<'py>(
    service: &Bound<'py, PyAny>,
    id: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let job = service.call_method1("get", ("jobs", id))?;
    if job
        .call_method1("get", ("market_feed", ""))?
        .ne(service.call_method0("feed_identity")?)?
    {
        return Err(PyValueError::new_err(
            "行情源或复权口径已变更，请发起新扫描",
        ));
    }
    let plan = job.get_item("plan")?;
    if job
        .call_method1("get", ("timing_version", 1))?
        .ne(service.call_method1("timing_version", (&plan,))?)?
    {
        if job.call_method1("get", ("done",))?.is_truthy()? {
            return Err(PyValueError::new_err("K 线时间口径已更新，请发起新扫描"));
        }
        let timing = service.call_method1("timing_version", (&plan,))?;
        let fingerprint = service.call_method1("fingerprint", (plan,))?;
        job.set_item("timing_version", timing)?;
        job.set_item("fingerprint", fingerprint)?;
    }
    let old = job.call_method1("get", ("started",))?;
    let started = if old.is_truthy()? {
        old
    } else {
        clock.call0()?
    };
    let phase_time = clock.call0()?;
    job.set_item("status", "running")?;
    job.set_item("started", started)?;
    job.set_item("phase", "resolving_scope")?;
    job.set_item("phase_started_at", phase_time)?;
    job.set_item("finished", job.py().None())?;
    service.call_method1("put", ("jobs", &job))?;
    Ok(job)
}
