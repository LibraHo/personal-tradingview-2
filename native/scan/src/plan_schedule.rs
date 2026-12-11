//! Select closed observation slots for the revision effective strictly before each close.
//! A recorded bar is final unless it has a retry deadline that is already due.
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyTuple},
};

#[pyfunction]
pub fn plan_schedule<'py>(
    versions: &Bound<'py, PyList>,
    stamps: Vec<f64>,
    grids: &Bound<'py, PyDict>,
    states: &Bound<'py, PyDict>,
    cutoff: &str,
    now: f64,
) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
    let py = versions.py();
    if versions.len() != stamps.len() {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "one timestamp is required for each plan revision",
        ));
    }
    let pending = PyList::empty(py);
    let upcoming = PyList::empty(py);
    let mut revision_periods = Vec::with_capacity(versions.len());
    for version in versions.iter() {
        let details = version.call_method1("get", ("details",))?;
        let period = if version.get_item("status")?.eq("active")? && details.is_truthy()? {
            details
                .call_method1("get", ("tracking_period",))?
                .extract::<Option<String>>()?
        } else {
            None
        };
        revision_periods.push(period);
    }
    let mut jobs = Vec::new();
    for (period, grid) in grids.iter() {
        let name = period.extract::<String>()?;
        let mut prev = None;
        for slot in grid.try_iter()? {
            let slot = slot?;
            let end = slot.get_item(1)?.extract::<i64>()?;
            let previous = prev.replace(end);
            if slot.get_item(2)?.lt(cutoff)? {
                continue;
            }
            // Explicit binary search keeps the same result as bisect_left even for an
            // imported history whose timestamps did not increase with revision number.
            let (mut lo, mut hi) = (0, stamps.len());
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if stamps[mid] < end as f64 {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            if lo == 0 || revision_periods[lo - 1].as_deref() != Some(&name) {
                continue;
            }
            if (end as f64) + 5. > now {
                upcoming.append(slot.get_item(1)?.add(5)?)?;
                break;
            }
            let state = states.get_item(end)?;
            if let Some(saved) = &state {
                if saved.is_truthy()? {
                    let retry = saved.get_item(0)?;
                    if !retry.is_truthy()? {
                        continue;
                    }
                    if retry.gt(now)? {
                        upcoming.append(retry)?;
                        continue;
                    }
                }
            }
            jobs.push((
                end,
                (
                    slot,
                    period.clone(),
                    versions.get_item(lo - 1)?,
                    previous,
                    state,
                )
                    .into_pyobject(py)?,
            ));
        }
    }
    jobs.sort_by_key(|(end, _)| *end);
    for (_, job) in jobs {
        pending.append(job)?;
    }
    Ok((pending, upcoming))
}

#[pyfunction]
pub fn plan_retry<'py>(
    market: &str,
    period: &str,
    today: &str,
    now: f64,
    attempts: &Bound<'py, PyAny>,
    days: &Bound<'py, PyDict>,
    session: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = days.py();
    let index = attempts.sub(1)?;
    let index = if index.gt(3)? {
        3_i32.into_pyobject(py)?.into_any()
    } else {
        index
    };
    let delay = PyTuple::new(py, [300, 1800, 7200, 86400])?
        .as_any()
        .get_item(index)?;
    let stamp = py.import("builtins")?.call_method1("int", (now,))?;
    if !matches!(period, "1d" | "1w" | "1mo") {
        return stamp.add(delay);
    }
    let mut next = None;
    for (day, kind) in days.iter() {
        if day.gt(today)? && (kind.eq("WHOLE")? || kind.eq("MORNING")? || kind.eq("AFTERNOON")?) {
            let close = session
                .call1((market, day, kind))?
                .get_item(1)?
                .extract::<f64>()? as i64
                + 5;
            next = Some(next.map_or(close, |old: i64| old.min(close)));
        }
    }
    let candidate = match next {
        Some(v) => v.into_pyobject(py)?.into_any(),
        None => stamp.add(86400)?,
    };
    let minimum = stamp.add(60)?;
    Ok(if candidate.lt(&minimum)? {
        minimum
    } else {
        candidate
    })
}
