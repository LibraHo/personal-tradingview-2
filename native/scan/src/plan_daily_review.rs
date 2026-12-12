//! Select completed trading days for journal backfill, retaining the last eligible day
//! even if a later calendar entry fails. Daily revisions take effect at the close.
use crate::plan_calendar::canonical_session;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySet},
};

#[pyclass]
#[derive(Default)]
pub struct DailyReview {
    #[pyo3(get)]
    expected: Option<String>,
}

#[pymethods]
impl DailyReview {
    #[new]
    fn new() -> Self {
        Self::default()
    }

    fn schedule<'py>(
        &mut self,
        market: &str,
        days: &Bound<'py, PyDict>,
        versions: &Bound<'py, PyList>,
        complete: &Bound<'py, PySet>,
        earliest: &Bound<'py, PyAny>,
        today: &Bound<'py, PyAny>,
        now: f64,
        long_only: bool,
        session: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let py = days.py();
        let stamps = crate::plan_schedule::stamps(versions)?;
        let ordered = PyList::empty(py);
        for (day, kind) in days.iter() {
            if kind.eq("WHOLE")? || kind.eq("MORNING")? || kind.eq("AFTERNOON")? {
                ordered.append(day)?;
            }
        }
        ordered.sort()?;
        let parse_date = py
            .import("datetime")?
            .getattr("date")?
            .getattr("fromisoformat")?;
        let missing = PyList::empty(py);
        self.expected = None;
        for (index, day) in ordered.iter().enumerate() {
            let date = parse_date.call1((&day,))?;
            if date.lt(earliest)? || date.gt(today)? {
                continue;
            }
            let kind = days.as_any().get_item(&day)?;
            let label: String = day.extract()?;
            let native = kind
                .extract::<String>()
                .ok()
                .and_then(|kind| canonical_session(market, &label, &kind));
            let end = match native {
                Some((_, close)) => close,
                None => session
                    .call1((market, &day, kind))?
                    .get_item(1)?
                    .extract()?,
            };
            // Imported revisions can have nonmonotonic timestamps. Follow bisect_right's
            // midpoint choices and upper-bound equality rule exactly.
            let (mut rev, mut hi) = (0, stamps.len());
            while rev < hi {
                let mid = rev + (hi - rev) / 2;
                if end < stamps[mid] {
                    hi = mid;
                } else {
                    rev = mid + 1;
                }
            }
            if now < end + 600. || rev == 0 {
                continue;
            }
            let version = versions.get_item(rev - 1)?;
            if !version.get_item("status")?.eq("active")? {
                continue;
            }
            let details = version.call_method1("get", ("details",))?;
            if !details.is_truthy()? {
                continue;
            }
            let track = details.call_method1("get", ("tracking_period",))?;
            if !track.is_truthy()? || (long_only && !track.eq("1w")? && !track.eq("1mo")?) {
                continue;
            }
            self.expected = Some(label);
            if !complete.contains(&day)? {
                let previous = index
                    .checked_sub(1)
                    .map(|n| ordered.get_item(n))
                    .transpose()?;
                missing.append((day, version, previous))?;
            }
        }
        Ok(missing)
    }
}

/// Select reference candles after the provider returns. Preserve object identity for
/// custom indicators and the original ordering of bars with duplicate timestamps.
#[pyfunction]
pub fn plan_reference_sessions<'py>(
    rows: &Bound<'py, PyAny>,
    mode: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(rows.py());
    for item in rows.try_iter()? {
        let bar = item?;
        if !mode.eq("all")? {
            let session = bar.call_method1("get", ("session",))?;
            if !session.eq("regular")?
                && !(mode.eq("extended")? && (session.eq("pre")? || session.eq("post")?))
            {
                continue;
            }
        }
        out.append(bar)?;
    }
    Ok(out)
}

#[pyfunction]
pub fn plan_merge_daily(record: &Bound<'_, PyAny>, saved: &Bound<'_, PyAny>) -> PyResult<()> {
    if saved
        .get_item("revision")?
        .eq(record.get_item("revision")?)?
    {
        for field in ["open_stop", "close_stop", "stop_hit"] {
            if record.get_item(field)?.is_none() {
                record.set_item(field, saved.get_item(field)?)?;
            }
        }
        let close = record.get_item("close_stop")?;
        let open = record.get_item("open_stop")?;
        if !close.is_none() && !open.is_none() {
            let change = close.sub(open)?.call_method1("__round__", (8,))?;
            record.set_item("change", change)?;
        }
    }
    Ok(())
}
