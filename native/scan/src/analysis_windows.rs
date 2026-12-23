//! Confirmed-candle samples, retracement levels and progressive Chan stroke lookbacks.
use nas_market_indicators::swings::{EXTENSIONS, RETRACEMENTS};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PySlice},
};
type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn analysis_valid_bars<'py>(rows: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
    let valid = PyList::empty(rows.py());
    for row in rows.try_iter()? {
        let r = row?;
        if !r.get_item(0)?.gt(0)? {
            continue;
        }
        let high = r.get_item(2)?;
        let open = r.get_item(1)?;
        let close = r.get_item(4)?;
        let top = if close.gt(&open)? { &close } else { &open };
        if !high.ge(top)? {
            continue;
        }
        let low = r.get_item(3)?;
        if !top.ge(&low)? || !low.gt(0)? {
            continue;
        }
        let bottom = if close.lt(&open)? { &close } else { &open };
        if !bottom.ge(low)? {
            continue;
        }
        let volume = r.get_item(5)?;
        if volume.is_none() || volume.ge(0)? {
            valid.append(r)?;
        }
    }
    Ok(valid)
}

#[pyfunction]
pub fn analysis_confirmed_bars<'py>(frame: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
    let limit=if frame.call_method1("get",("expanded",false))?.is_truthy()? {240} else {80};
    analysis_valid_bars(
        &frame
            .get_item("bars")?
            .get_item(PySlice::new(frame.py(), -limit, -1, 1))?,
    )
}

fn level<'py>(ratio: &Obj<'py>, price: Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(price.py());
    result.set_item("ratio", ratio)?;
    result.set_item("price", price)?;
    Ok(result)
}

#[pyfunction]
pub fn analysis_retracement<'py>(
    bars: &Obj<'py>,
    anchors: &Obj<'py>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    if anchors.len()? < 2 {
        return Ok(None);
    }
    let py = bars.py();
    let start = anchors.get_item(-2)?;
    let end = anchors.get_item(-1)?;
    let a = start.get_item("price")?;
    let b = end.get_item("price")?;
    // Keep integer endpoints (and large integer differences) for stable JSON drawing IDs.
    let back = a.sub(&b)?;
    let levels = PyList::empty(py);
    for weight in RETRACEMENTS {
        let ratio = if weight == 0. || weight == 1. {
            (weight as i32).into_pyobject(py)?.into_any()
        } else {
            weight.into_pyobject(py)?.into_any()
        };
        levels.append(level(&ratio, b.add(back.mul(&ratio)?)?)?)?;
    }
    let delta = b.sub(&a)?;
    let direction = if delta.gt(0)? { 1 } else { -1 };
    let mut intact = true;
    let mut last = None;
    for row in bars.try_iter()? {
        let row = row?;
        if row.get_item(0)?.gt(end.get_item("time")?)? {
            let close = row.get_item(4)?;
            if intact {
                intact = close.sub(&a)?.mul(direction)?.ge(0)?;
            }
            last = Some(close);
        }
    }
    let breakout = match last {
        Some(p) => p.sub(&b)?.mul(direction)?.gt(0)?,
        None => false,
    };
    let extensions = PyList::empty(py);
    for weight in EXTENSIONS {
        let ratio = weight.into_pyobject(py)?.into_any();
        let price = a.add(delta.mul(&ratio)?)?;
        if price.gt(0)? {
            extensions.append(level(&ratio, price)?)?;
        }
    }
    let result = PyDict::new(py);
    result.set_item("points", PyList::new(py, [start, end])?)?;
    result.set_item("levels", levels)?;
    result.set_item("extensions", &extensions)?;
    result.set_item(
        "extend_by_default",
        !extensions.is_empty() && intact && breakout,
    )?;
    Ok(Some(result))
}

#[pyfunction]
pub fn analysis_stroke_preview<'py>(
    bars: &Obj<'py>,
    stale: &Obj<'py>,
    candidates: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    stroke_preview_with(bars, stale, |bars| candidates.call1((bars,)))
}

fn stroke_preview_with<'py>(
    bars: &Obj<'py>, stale: &Obj<'py>,
    mut candidates: impl FnMut(&Obj<'py>) -> PyResult<Obj<'py>>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = bars.py();
    let proposals = candidates(bars)?;
    let candles = PyList::empty(py);
    let trace = PyList::empty(py);
    let slice = PySlice::new(py, 0, 5, 1);
    for row in bars.try_iter()? {
        let row = row?;
        candles.append(row.get_item(&slice)?)?;
        trace.append(PyList::new(py, [row.get_item(0)?, row.get_item(4)?])?)?;
    }
    let result = PyDict::new(py);
    result.set_item("proposals", &proposals)?;
    result.set_item("evaluated", proposals.len()?)?;
    result.set_item("stale", stale)?;
    result.set_item("candles", candles)?;
    result.set_item("trace", trace)?;
    Ok(result)
}

#[pyfunction]
pub fn analysis_adaptive_strokes<'py>(
    frame: &Obj<'py>,
    read_older: &Obj<'py>,
    candidates: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    adaptive_strokes_with(frame, |cursor, need| read_older.call1((cursor, need)),
                          |bars| candidates.call1((bars,))).map(|(preview, _)| preview)
}

/// The final candidate preview and its exact OHLCV window are inseparable.
/// Native callers need the original rows, including volume, to build the
/// review key and check each endpoint against the same snapshot.
pub(crate) fn adaptive_strokes_with<'py>(
    frame: &Obj<'py>,
    mut read_older: impl FnMut(&Obj<'py>, usize) -> PyResult<Obj<'py>>,
    mut candidates: impl FnMut(&Obj<'py>) -> PyResult<Obj<'py>>,
) -> PyResult<(Bound<'py, PyDict>, Bound<'py, PyList>)> {
    let py = frame.py();
    let mut bars = analysis_confirmed_bars(frame)?;
    let mut cursor = if bars.is_empty() {
        frame.get_item("bars")?.get_item(0)?.get_item(0)?
    } else { bars.get_item(0)?.get_item(0)? };
    let mut stale = frame.get_item("stale")?;
    let mut pages = 0;
    let mut more = true;
    let mut status = "limit";
    let six=frame.call_method1("get",("six",false))?.is_truthy()?;
    let mut prior_structure = None;
    let mut previous = py.None().into_bound(py);
    let mut counts = Vec::new();
    let mut result = None;
    let mut selected = PyList::empty(py);
    let full = frame.call_method1("get",("chan_full",false))?.is_truthy()?;
    let targets = if bars.len()>79 {vec![bars.len(),319,639]} else {vec![79usize,159,319,639]};
    for target in targets {
        while bars.len() < target && more {
            if pages >= 12 {
                status = "page_limit";
                more = false;
                break;
            }
            let need = target - bars.len();
            let page = read_older(&cursor, need)?;
            pages += 1;
            if page.call_method1("get", ("issue",))?.is_truthy()? {
                status = "unavailable";
                more = false;
                break;
            }
            let mut changed = false;
            for key in ["series_revision", "provider", "adjustment"] {
                if frame
                    .call_method1("get", (key,))?
                    .ne(page.call_method1("get", (key,))?)?
                {
                    changed = true;
                    break;
                }
            }
            if changed {
                status = "changed";
                more = false;
                break;
            }
            let older = PyDict::new(py);
            for row in analysis_valid_bars(&page.get_item("bars")?)?.iter() {
                let time = row.get_item(0)?;
                if time.lt(&cursor)? {
                    older.set_item(time, row)?;
                }
            }
            let keys = py
                .import("builtins")?
                .call_method1("sorted", (&older,))?
                .downcast_into::<PyList>()?;
            let prefix = PyList::empty(py);
            for key in keys.iter().skip(keys.len().saturating_sub(need)) {
                prefix.append(older.as_any().get_item(key)?)?;
            }
            prefix.call_method1("extend", (&bars,))?;
            bars = prefix;
            if !stale.is_truthy()? {
                stale = page.get_item("stale")?;
            }
            let next = page.call_method1("get", ("next_before",))?;
            more = page.call_method1("get", ("has_more", false))?.is_truthy()?;
            if !more {
                status = "exhausted";
            } else if !(next.is_instance_of::<PyInt>() || next.is_instance_of::<PyFloat>())
                || !next.gt(0)?
                || !next.lt(&cursor)?
            {
                more = false;
                status = "unavailable";
            }
            cursor = next;
        }
        // Full-history charts can only stop for stability at 639, with
        // 319 as the comparison window. Keep page counts, but avoid the
        // two discarded previews. A failed next page still needs a preview
        // of the last available window, even if its length did not change.
        if counts.last() == Some(&bars.len()) {
            if result.is_some() {
                break;
            }
        } else {
            counts.push(bars.len());
        }
        if full && more && bars.len() < 319 {
            continue;
        }
        let preview = stroke_preview_with(bars.as_any(), &stale, &mut candidates)?;
        selected = bars.clone();
        let proposals = preview.as_any().get_item("proposals")?;
        let lines = if proposals.is_truthy()? {
            proposals.get_item(0)?.get_item("lines")?
        } else {
            PyList::empty(py).into_any()
        };
        result = Some(preview);
        // Keep the full path for centers seeded before the recent six strokes.
        let n = lines.len()?;
        let recent = lines.get_item(PySlice::new(py, -6, n as isize, 1))?;
        let structure = if n>=6 && bars.len()>=159 {
            crate::chan_report::signature(bars.as_any(),six)?
        } else { None };
        // A stable visual suffix alone cannot guarantee a stable first locked
        // pivot. Reports consumed alongside scanners request the same 639 bars.
        if (!full || bars.len()>=639) && bars.len()>=319 && structure.is_some() && structure==prior_structure && recent.eq(&previous)?
            && matches!(status, "limit" | "exhausted") {
            status = "stable";
            break;
        }
        prior_structure = structure;
        previous = recent;
        if !more {
            break;
        }
    }
    let result = result.expect("first lookback produces a preview");
    let lookback = PyDict::new(py);
    lookback.set_item("status", status)?;
    lookback.set_item("counts", counts)?;
    result.set_item("lookback", lookback)?;
    Ok((result, selected))
}
