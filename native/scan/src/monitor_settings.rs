//! Normalize persisted scan schedules, recurring windows, and monitor expiry.
use pyo3::{
    exceptions::{PyKeyError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString},
};
use std::collections::BTreeSet;

pub const MAX_EXPIRY: i64 = 253402271999;

fn error(message: &str) -> PyErr {
    PyValueError::new_err(message.to_owned())
}

fn decimal(py: Python<'_>, ch: char) -> Option<u32> {
    if ch.is_ascii_digit() {
        return ch.to_digit(10);
    }
    // V1 accepts Unicode decimal digits in the two regex positions written as \d.
    py.get_type::<PyInt>()
        .call1((ch.to_string(),))
        .ok()?
        .extract()
        .ok()
}

fn clock(value: &Bound<'_, PyAny>) -> Option<u32> {
    let s = value.extract::<String>().ok()?;
    let mut chars = s.chars();
    let tens = chars.next()?;
    let ones = chars.next()?;
    if chars.next()? != ':' {
        return None;
    }
    let mt = chars.next()?;
    let mu = chars.next()?;
    if chars.next().is_some() || !('0'..='5').contains(&mt) {
        return None;
    }
    let hour = match tens {
        '0' | '1' => tens.to_digit(10)? * 10 + decimal(value.py(), ones)?,
        '2' if ('0'..='3').contains(&ones) => 20 + ones.to_digit(10)?,
        _ => return None,
    };
    Some(hour * 60 + 10 * mt.to_digit(10)? + decimal(value.py(), mu)?)
}

#[pyfunction]
pub fn validate_schedule<'py>(
    py: Python<'py>,
    schedule: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    if schedule.is_none() {
        return Ok(None);
    }
    let kind_error = || error("定时配置 kind 须为 daily");
    let d = schedule.downcast::<PyDict>().map_err(|_| kind_error())?;
    if !d
        .get_item("kind")?
        .is_some_and(|v| v.eq("daily").unwrap_or(false))
    {
        return Err(kind_error());
    }
    let times = d
        .get_item("times")?
        .and_then(|v| v.downcast_into::<PyList>().ok())
        .filter(|v| (1..=24).contains(&v.len()))
        .ok_or_else(|| error("每天须设置 1–24 个扫描时间"))?;
    let mut sorted = BTreeSet::new();
    for t in times {
        if clock(&t).is_none() {
            return Err(error("扫描时间格式须为 HH:MM"));
        }
        sorted.insert(t.extract::<String>()?);
    }
    let weekdays = match d.get_item("weekdays")? {
        None => (0_u8..=4).collect::<BTreeSet<_>>(),
        Some(v) => {
            let invalid = || error("weekdays 使用 0（周一）至 6（周日）");
            let list = v.downcast::<PyList>().map_err(|_| invalid())?;
            if list.is_empty() {
                return Err(invalid());
            }
            let mut days = BTreeSet::new();
            for d in list {
                if !d.is_exact_instance_of::<PyInt>() {
                    return Err(invalid());
                }
                days.insert(
                    d.extract::<u8>()
                        .ok()
                        .filter(|&n| n < 7)
                        .ok_or_else(invalid)?,
                );
            }
            days
        }
    };
    let zone = d
        .get_item("timezone")?
        .unwrap_or_else(|| PyString::new(py, "Asia/Shanghai").into_any());
    if let Err(e) = py.import("zoneinfo")?.getattr("ZoneInfo")?.call1((&zone,)) {
        if e.is_instance_of::<PyKeyError>(py)
            || e.is_instance_of::<PyTypeError>(py)
            || e.is_instance_of::<PyValueError>(py)
        {
            return Err(error("定时时区无效"));
        }
        return Err(e);
    }
    let result = PyDict::new(py);
    result.set_item("kind", "daily")?;
    result.set_item("times", PyList::new(py, sorted)?)?;
    result.set_item("weekdays", PyList::new(py, weekdays)?)?;
    result.set_item("timezone", zone)?;
    Ok(Some(result))
}

#[pyfunction]
pub fn validate_windows<'py>(
    py: Python<'py>,
    value: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    if value.is_none() {
        return Ok(result);
    }
    let invalid = || error("监控时段市场须为 CN 或 US");
    let d = value.downcast::<PyDict>().map_err(|_| invalid())?;
    if d.keys()
        .iter()
        .any(|k| !matches!(k.extract::<String>().as_deref(), Ok("CN" | "US")))
    {
        return Err(invalid());
    }
    for market in ["CN", "US"] {
        let Some(value) = d.get_item(market)? else {
            continue;
        };
        let rows = value
            .downcast::<PyList>()
            .ok()
            .filter(|l| (1..=8).contains(&l.len()))
            .ok_or_else(|| error("每个市场须设置 1–8 段时间"))?;
        let exchange = if market == "CN" {
            "Asia/Shanghai"
        } else {
            "America/New_York"
        };
        let mut common_zone = None;
        let mut used = [Vec::new(), Vec::new()];
        let mut output = Vec::new();
        for row in rows {
            let invalid = || error("监控时段须填写 HH:MM 格式的开始和结束时间");
            let fields = row.downcast::<PyDict>().map_err(|_| invalid())?;
            if fields.keys().iter().any(|k| {
                !matches!(
                    k.extract::<String>().as_deref(),
                    Ok("start" | "end" | "basis" | "timezone")
                )
            }) {
                return Err(invalid());
            }
            let start = fields.get_item("start")?.ok_or_else(invalid)?;
            let end = fields.get_item("end")?.ok_or_else(invalid)?;
            let a = clock(&start).ok_or_else(invalid)?;
            let b = clock(&end).ok_or_else(invalid)?;
            let zone = match fields.get_item("timezone")? {
                None => exchange.to_owned(),
                Some(v) => v.extract::<String>().unwrap_or_default(),
            };
            if zone != exchange && zone != "Asia/Shanghai" {
                return Err(error("监控时段时区须为交易所时区或北京时间"));
            }
            if common_zone.as_ref().is_some_and(|prev| prev != &zone) {
                return Err(error("同一市场的监控时段须使用同一时区"));
            }
            common_zone = Some(zone);
            let basis = fields.get_item("basis")?;
            let review = basis.is_some();
            if let Some(basis) = basis {
                if market != "CN" || !basis.eq("close")? {
                    return Err(error("A 股盘后复查须使用收盘行情"));
                }
            }
            if a == b || (market == "CN" && a > b) {
                return Err(error("同一时段的起止时间须不同，A 股时段不能跨日"));
            }
            if review && a < 900 {
                return Err(error("A 股盘后复查的开始时间须在 15:00 或以后"));
            }
            if market == "CN" && !review && !(a < 690 && b > 570 || a < 900 && b > 780) {
                return Err(error("A 股窗口须覆盖上午或下午的交易时间"));
            }
            let spans = &mut used[usize::from(review)];
            let current = if a < b {
                vec![(a, b)]
            } else {
                vec![(a, 1440), (0, b)]
            };
            for &(x, y) in &current {
                if spans.iter().any(|&(l, r)| x.max(l) < y.min(r)) {
                    return Err(error("同一市场的监控时段不能重叠"));
                }
            }
            spans.extend(current);
            output.push((start.extract::<String>()?, fields.copy()?));
        }
        output.sort_by(|a, b| a.0.cmp(&b.0));
        result.set_item(
            market,
            PyList::new(py, output.into_iter().map(|(_, row)| row))?,
        )?;
    }
    Ok(result)
}

#[pyfunction]
#[pyo3(signature=(value,now=None))]
pub fn normalize_validity<'py>(
    py: Python<'py>,
    value: &Bound<'py, PyAny>,
    now: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    if value.is_none() {
        out.set_item("mode", "always")?;
        return Ok(out);
    }
    let invalid = || error("有效期须为一次性、一直有效或指定截止时间");
    let d = value.downcast::<PyDict>().map_err(|_| invalid())?;
    let mode = d.get_item("mode")?.ok_or_else(invalid)?;
    if !mode.eq("once")? && !mode.eq("always")? && !mode.eq("until")? {
        return Err(invalid());
    }
    out.set_item("mode", &mode)?;
    if !mode.eq("until")? {
        if d.len() != 1 {
            return Err(error("仅指定截止时间时可填写 expires_at"));
        }
    } else {
        let expiry_error = || error("expires_at 须为 UTC 时间戳（整数秒）");
        let end = d.get_item("expires_at")?.ok_or_else(expiry_error)?;
        if d.len() != 2
            || !end.is_exact_instance_of::<PyInt>()
            || !end.gt(0)?
            || end.gt(MAX_EXPIRY)?
        {
            return Err(expiry_error());
        }
        if let Some(now) = now {
            if end.le(now)? {
                return Err(error("截止时间须晚于当前时间"));
            }
        }
        out.set_item("expires_at", end)?;
    }
    Ok(out)
}

#[pyfunction]
pub fn validity_status(
    monitor: &Bound<'_, PyAny>,
    now: &Bound<'_, PyAny>,
) -> PyResult<&'static str> {
    let value = monitor.call_method1("get", ("validity",))?;
    if value.is_truthy()? {
        let mode = value.call_method1("get", ("mode",))?;
        if mode.eq("once")?
            && monitor
                .call_method1("get", ("triggered_event_id",))?
                .is_truthy()?
        {
            return Ok("triggered");
        }
        if mode.eq("until")? && now.ge(value.get_item("expires_at")?)? {
            return Ok("expired");
        }
    }
    Ok("active")
}

#[pyfunction]
pub fn stop_monitor(monitor: &Bound<'_, PyDict>) -> PyResult<()> {
    monitor.set_item("enabled", false)?;
    monitor.set_item("next_run", 0)?;
    monitor.set_item("force_run", false)
}
