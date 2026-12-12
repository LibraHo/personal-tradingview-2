//! Tail length, live-session freshness and revision checks for scanner history reads.
use crate::{
    calendar::market_zone,
    extended_session::us_segments,
    monitor_clock::{local, segments},
};
use chrono::{DateTime, Timelike};
use chrono_tz::Tz;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict};

fn exchange_time(timestamp: f64, zone: Tz) -> PyResult<DateTime<Tz>> {
    local(timestamp, zone).ok_or_else(|| PyValueError::new_err("timestamp out of range"))
}

#[pyclass]
pub struct ScanTail {
    now: f64,
    us: bool,
    local_time: DateTime<Tz>,
    freshness: f64,
    #[pyo3(get)]
    pub(crate) tail_days: i64,
}

#[pymethods]
impl ScanTail {
    #[new]
    #[pyo3(signature=(symbol, period, now, required, native_due, latest, retention))]
    pub(crate) fn new(
        symbol: &str,
        period: &str,
        now: f64,
        required: Option<f64>,
        native_due: Option<f64>,
        latest: Option<f64>,
        retention: Option<i64>,
    ) -> PyResult<Self> {
        let us = symbol.starts_with("US.");
        let zone = market_zone(us);
        let local_time = exchange_time(now, zone)?;
        let anchor = latest.into_iter().chain(native_due).fold(now, f64::min);
        let elapsed = local_time.date_naive() - exchange_time(anchor, zone)?.date_naive();
        let label_days = match period {
            "1w" => 7,
            "1mo" => 31,
            _ => 0,
        };
        let span = (elapsed.num_days() + 2).max(2) + label_days;
        let freshness = native_due
            .filter(|v| *v != 0.)
            .or(required.filter(|v| *v != 0.))
            .unwrap_or(now);
        Ok(Self {
            now,
            us,
            local_time,
            freshness,
            tail_days: span.min(retention.unwrap_or(span)),
        })
    }

    #[pyo3(signature=(known, latest))]
    pub(crate) fn read_days(&self, known: i64, latest: Option<f64>) -> i64 {
        if latest.is_none_or(|t| self.now - t <= self.tail_days as f64 * 86400.) {
            self.tail_days.max(known)
        } else {
            self.tail_days
        }
    }

    pub(crate) fn session_open(&self, days: &Bound<'_, PyDict>, mode: &str) -> PyResult<bool> {
        if mode == "regular" {
            let day = self.local_time.date_naive().to_string();
            let kind = days
                .get_item(day)?
                .and_then(|v| v.extract::<String>().ok())
                .unwrap_or_default();
            let minute = (self.local_time.hour() * 60 + self.local_time.minute()) as i64;
            return Ok(segments(self.us, &kind)
                .into_iter()
                .any(|(a, b, k)| k == "regular" && a <= minute && minute < b));
        }
        for (_, ranges) in us_segments(days.py(), days, mode)? {
            for span in ranges.try_iter()? {
                let span = span?;
                if span.get_item(0)?.le(self.now)? && span.get_item(1)?.gt(self.now)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub(crate) fn reusable(
        &self,
        success: f64,
        live_session: bool,
        main: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        if success >= self.freshness {
            if !live_session {
                return Ok(true);
            }
            let refresh = match main.getattr("REFRESH") {
                Ok(refresh) => refresh.extract::<f64>()?,
                Err(e) if e.is_instance_of::<pyo3::exceptions::PyAttributeError>(main.py()) => 120.,
                Err(e) => return Err(e),
            };
            return Ok(self.now - success <= refresh);
        }
        Ok(false)
    }

    pub(crate) fn exhausted(&self, required: Option<f64>, period: &str) -> PyResult<()> {
        let label = if let Some(close) = required.filter(|t| *t != 0.) {
            exchange_time(close, self.local_time.timezone())?
                .format("%Y-%m-%dT%H:%M%:z")
                .to_string()
        } else {
            "交易日历内无已收线".to_owned()
        };
        Err(PyValueError::new_err(format!(
            "重新读取后仍未覆盖应有的收盘行情 {label}（{period} K 线缺失或延迟）"
        )))
    }
}

#[pyfunction]
pub fn scan_check_tail(payload: &Bound<'_, PyAny>, scope: &Bound<'_, PyAny>) -> PyResult<()> {
    if payload.call_method1("get", ("stale",))?.is_truthy()? {
        let mut reason = "数据源返回过期行情".to_owned();
        for key in ["history_notice", "error"] {
            let value = payload.call_method1("get", (key,))?;
            if value.is_truthy()? {
                reason = value.str()?.to_string();
                break;
            }
        }
        return Err(PyValueError::new_err(format!(
            "行情过期，收盘后刷新失败：{reason}"
        )));
    }
    if scope.is_truthy()?
        && payload
            .call_method1("get", ("series_revision", scope))?
            .ne(scope)?
    {
        return Err(PyValueError::new_err("行情复权口径已变更"));
    }
    Ok(())
}
