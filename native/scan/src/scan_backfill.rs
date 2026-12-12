//! Keep the cursor, stale/revision checks and calendar coverage in sync during scanner backfill.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PySlice},
};
type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn scan_bars_check(series: &Obj<'_>, clock: &Obj<'_>) -> PyResult<()> {
    let end = series.getattr("session_end")?;
    if !end.is_none() && clock.call0()?.ge(end)? {
        return Err(PyValueError::new_err("已到监控时段结束时间"));
    }
    let scope = series.getattr("scope")?;
    if !scope.is_none()
        && series
            .getattr("main")?
            .call_method1(
                "scope_for",
                (series.getattr("symbol")?, series.getattr("source_period")?),
            )?
            .ne(scope)?
    {
        return Err(PyValueError::new_err("行情复权口径已变更，请重试扫描"));
    }
    Ok(())
}

fn scan_bars_merge(series: &Obj<'_>, app: &Obj<'_>, bars: &Obj<'_>) -> PyResult<()> {
    let raw = crate::scan_history_rows::scan_merge_page(
        series.py(),
        series.getattr("native")?.downcast()?,
        bars,
    )?;
    let now = app.getattr("time")?.call_method0("time")?;
    let mode = series.getattr("mode")?;
    let days = series.getattr("days")?;
    let period = series.getattr("period")?;
    let aggregate = series.getattr("aggregate")?;
    let rows = if mode.eq("regular")? && !aggregate.is_truthy()? {
        app.call_method1(
            "annotate",
            (&raw, series.getattr("symbol")?, period, days, now),
        )?
    } else {
        let segments = app.call_method1("us_segments", (days, mode))?;
        app.call_method1("extended_bars", (&raw, period, segments, now, aggregate))?
    };
    series.set_item(PySlice::full(series.py()), rows)?;
    if series.getattr("cursor")?.is_none() {
        series.setattr("cursor", raw.get_item(0)?.get_item("time")?)?;
    }
    Ok(())
}

fn scan_calendar_backfill<'py>(
    series: &Obj<'py>,
    app: &Obj<'py>,
    oldest: &Obj<'py>,
) -> PyResult<Option<(Obj<'py>, Obj<'py>, Obj<'py>)>> {
    let py = series.py();
    let symbol = series.getattr("symbol")?;
    let zone = app
        .getattr("ZONES")?
        .get_item(app.call_method1("market_of", (&symbol,))?)?;
    let day = || {
        app.getattr("datetime")?
            .call_method1("fromtimestamp", (oldest, &zone))?
            .call_method0("date")
    };
    let oldest_day = day()?;
    let start = series.getattr("calendar_start")?;
    if !start.is_truthy()? || oldest_day.call_method0("isoformat")?.ge(&start)? {
        return Ok(None);
    }
    let args = PyDict::new(py);
    args.set_item("day", 1)?;
    let first = oldest_day
        .call_method("replace", (), Some(&args))?
        .sub(app.call_method1("timedelta", (7,))?)?;
    let main = series.getattr("main")?;
    let feed = py
        .import("builtins")?
        .call_method1("getattr", (&main, "market_data", py.None()))?;
    if !feed.hasattr("for_market")? {
        return Ok(None);
    }
    let provider = feed
        .call_method1("for_market", (&symbol, "trading_days"))?
        .getattr("provider")?;
    let reader = py
        .import("builtins")?
        .call_method1("getattr", (provider, "trading_days_between", py.None()))?;
    if reader.is_none() {
        if day()?
            .call_method0("isoformat")?
            .lt(series.getattr("calendar_start")?)?
        {
            return Err(PyValueError::new_err("缺少历史交易日历，无法确认 K 线"));
        }
        return Ok(None);
    }
    let end = app
        .getattr("date")?
        .call_method1("fromisoformat", (series.getattr("calendar_start")?,))?;
    Ok(Some((reader, first, end)))
}

fn scan_calendar_page<'py>(
    series: &Obj<'py>,
    app: &Obj<'py>,
    reader: &Obj<'py>,
    first: &Obj<'py>,
    end: &Obj<'py>,
) -> PyResult<Option<(Obj<'py>, Obj<'py>)>> {
    if !first.lt(end)? {
        return Ok(None);
    }
    series.call_method0("check")?;
    let limit = end.sub(app.call_method1("timedelta", (360,))?)?;
    let start = if limit.gt(first)? {
        limit
    } else {
        first.clone()
    };
    let future = app.getattr("asyncio")?.call_method1(
        "to_thread",
        (reader, series.getattr("symbol")?, &start, end),
    )?;
    Ok(Some((start, future)))
}

fn scan_older_request<'py>(
    series: &Obj<'py>,
    needed: &Obj<'py>,
) -> PyResult<Option<(Obj<'py>, Obj<'py>)>> {
    series.call_method0("check")?;
    if !series.getattr("has_more")?.is_truthy()? {
        return Ok(None);
    }
    let before = series.getattr("cursor")?;
    if before.is_none() {
        return Ok(None);
    }
    let py = series.py();
    let b = py.import("builtins")?;
    let clamp = |v: &Obj<'py>| b.call_method1("min", (2000, v));
    let mut limit = clamp(&b.call_method1("max", (2, needed.sub(series.len()?)?))?)?;
    if series.getattr("aggregate")?.is_truthy()? {
        let period = series.getattr("period")?;
        let mins = b.call_method1("int", (period.get_item(PySlice::new(py, 0, -1, 1))?,))?;
        limit = clamp(&limit.mul(mins)?.floor_div(60)?)?;
    }
    let args = (
        series.getattr("symbol")?,
        series.getattr("source_period")?,
        series.getattr("mode")?,
        &before,
        limit,
    );
    let main = series.getattr("main")?;
    let future = if main.hasattr("older_history_page")? {
        let base = 2_i32.into_pyobject(py)?.into_any();
        let power = b.call_method1("min", (5, series.getattr("empty_pages")?))?;
        let exp = base.call_method1("__pow__", (power,))?;
        let kw = PyDict::new(py);
        kw.set_item("scan", true)?;
        kw.set_item("expansion", b.call_method1("min", (32, exp))?)?;
        main.call_method("older_history_page", args, Some(&kw))?
    } else {
        main.call_method1("older_bars", args)?
    };
    Ok(Some((before, future)))
}

fn scan_older_chunk<'py>(
    series: &Obj<'py>,
    page: &Obj<'py>,
    before: &Obj<'py>,
) -> PyResult<Bound<'py, PyList>> {
    series.call_method0("check")?;
    let scope = series.getattr("scope")?;
    if page.call_method1("get", ("stale",))?.is_truthy()?
        || (scope.is_truthy()?
            && page
                .call_method1("get", ("series_revision", &scope))?
                .ne(&scope)?)
    {
        return Err(PyValueError::new_err("历史回补行情过期或复权口径已变更"));
    }
    let rows = PyList::empty(series.py());
    for bar in page.get_item("bars")?.try_iter()? {
        let bar = bar?;
        if bar.get_item("time")?.lt(before)? {
            rows.append(bar)?;
        }
    }
    Ok(rows)
}

fn scan_older_finish<'py>(
    series: &Obj<'py>,
    page: &Obj<'py>,
    chunk: &Obj<'py>,
    before: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = series.py();
    let cursor = page.get_item("next_before")?;
    series.setattr("cursor", &cursor)?;
    let more = page.get_item("has_more")?;
    let more = if more.is_truthy()? {
        cursor.lt(before)?.into_pyobject(py)?.to_owned().into_any()
    } else {
        more
    };
    series.setattr("has_more", &more)?;
    if chunk.is_truthy()? {
        series.setattr("empty_pages", 0)?;
        Ok(true.into_pyobject(py)?.to_owned().into_any())
    } else {
        series.setattr("empty_pages", series.getattr("empty_pages")?.add(1)?)?;
        Ok(more)
    }
}

use crate::scan_io::ScanRequest;

#[pyfunction]
pub fn scan_merge(series: Py<PyAny>, app: Py<PyAny>, bars: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let pending = Python::with_gil(|py| -> PyResult<_> {
            let rows = series.bind(py);
            rows.call_method0("check")?;
            if !bars.bind(py).is_truthy()? {
                return Ok(None);
            }
            let oldest = crate::scan_history_rows::scan_page_oldest(py, bars.bind(py))?;
            Ok(Some(
                rows.call_method1("extend_calendar", (oldest,))?.unbind(),
            ))
        })?;
        if let Some(pending) = pending {
            io.wait(pending).await?;
            Python::with_gil(|py| scan_bars_merge(series.bind(py), app.bind(py), bars.bind(py)))?;
        }
        Ok(Python::with_gil(|py| py.None()))
    })
}

#[pyfunction]
pub fn scan_extend_calendar(series: Py<PyAny>, app: Py<PyAny>, oldest: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let bounds = Python::with_gil(|py| {
            scan_calendar_backfill(series.bind(py), app.bind(py), oldest.bind(py)).map(|v| {
                v.map(|(reader, first, end)| (reader.unbind(), first.unbind(), end.unbind()))
            })
        })?;
        if let Some((reader, first, mut end)) = bounds {
            while let Some((start, pending)) = Python::with_gil(|py| {
                scan_calendar_page(
                    series.bind(py),
                    app.bind(py),
                    reader.bind(py),
                    first.bind(py),
                    end.bind(py),
                )
                .map(|v| v.map(|(s, p)| (s.unbind(), p.unbind())))
            })? {
                let days = io.wait(pending).await?;
                // Commit each completed page. A later failure must not skip the gap.
                Python::with_gil(|py| {
                    let rows = series.bind(py);
                    rows.getattr("days")?.call_method1("update", (days,))?;
                    rows.setattr("calendar_start", start.bind(py).call_method0("isoformat")?)
                })?;
                end = start;
            }
        }
        Ok(Python::with_gil(|py| py.None()))
    })
}

#[pyfunction]
pub fn scan_older(series: Py<PyAny>, needed: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let request = Python::with_gil(|py| {
            scan_older_request(series.bind(py), needed.bind(py))
                .map(|v| v.map(|(before, pending)| (before.unbind(), pending.unbind())))
        })?;
        let Some((before, pending)) = request else {
            return Python::with_gil(|py| {
                Ok(false.into_pyobject(py)?.to_owned().into_any().unbind())
            });
        };
        let page = io.wait(pending).await?;
        let (chunk, pending) = Python::with_gil(|py| -> PyResult<_> {
            let rows = series.bind(py);
            let chunk = scan_older_chunk(rows, page.bind(py), before.bind(py))?;
            let merge = rows.call_method1("merge", (&chunk,))?;
            Ok((chunk.into_any().unbind(), merge.unbind()))
        })?;
        io.wait(pending).await?;
        Python::with_gil(|py| {
            scan_older_finish(
                series.bind(py),
                page.bind(py),
                chunk.bind(py),
                before.bind(py),
            )
            .map(Bound::unbind)
        })
    })
}
