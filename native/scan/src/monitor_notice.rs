//! Monitor activation notices group scheduled weekdays in the recipient's timezone.
use crate::{calendar::wall_timestamp, monitor_clock::local};
use chrono::{Datelike, NaiveTime, TimeZone};
use chrono_tz::{America::New_York, Asia::Shanghai, Tz};
use pyo3::{
    prelude::*,
    types::{PyDict, PyString},
};

struct ClockText {
    day: i32,
    beijing: i32,
    text: String,
}

fn clock_text(
    stamp: &Bound<'_, PyAny>,
    zone: &str,
    clock: &str,
    tomorrow: bool,
) -> PyResult<ClockText> {
    let zone_id = match zone {
        "America/New_York" => Some(New_York),
        "Asia/Shanghai" => Some(Shanghai),
        "UTC" => Some(Tz::UTC),
        _ => None,
    };
    if let (Some(zone), Ok(seconds), Ok(time)) = (
        zone_id,
        stamp.extract::<f64>(),
        NaiveTime::parse_from_str(clock, "%H:%M"),
    ) {
        if clock.len() == 5 {
            if let Some(day) = local(seconds, zone).and_then(|t| {
                if tomorrow {
                    t.date_naive().succ_opt()
                } else {
                    Some(t.date_naive())
                }
            }) {
                if let Some(bj) = wall_timestamp(zone, day.and_time(time))
                    .and_then(|s| Shanghai.timestamp_opt(s, 0).single())
                {
                    let same_zone = zone == Shanghai;
                    return Ok(ClockText {
                        day: day.num_days_from_ce(),
                        beijing: if same_zone {
                            day.num_days_from_ce()
                        } else {
                            bj.date_naive().num_days_from_ce()
                        },
                        text: if same_zone {
                            time.format("%H:%M").to_string()
                        } else {
                            bj.format("%H:%M").to_string()
                        },
                    });
                }
            }
        }
    }
    // Preserve the installed IANA zone aliases and the ISO clock syntax used by older monitors.
    let py = stamp.py();
    let zones = py.import("zoneinfo")?.getattr("ZoneInfo")?;
    let zone = zones.call1((zone,))?;
    let dates = py.import("datetime")?;
    let datetime = dates.getattr("datetime")?;
    let day = datetime
        .call_method1("fromtimestamp", (stamp, &zone))?
        .call_method0("date")?;
    let day = day.add(dates.getattr("timedelta")?.call1((u8::from(tomorrow),))?)?;
    let options = PyDict::new(py);
    options.set_item("tzinfo", zone)?;
    let value = datetime
        .call_method1("fromisoformat", (format!("{}T{clock}", day.str()?),))?
        .call_method("replace", (), Some(&options))?;
    let bj = value.call_method1("astimezone", (zones.call1(("Asia/Shanghai",))?,))?;
    Ok(ClockText {
        day: day.call_method0("toordinal")?.extract()?,
        beijing: bj.call_method0("toordinal")?.extract()?,
        text: bj.call_method1("strftime", ("%H:%M",))?.extract()?,
    })
}

fn cadence(schedule: &Bound<'_, PyAny>, stamp: &Bound<'_, PyAny>) -> PyResult<String> {
    let zone: String = schedule.get_item("timezone")?.extract()?;
    let mut groups: Vec<(Vec<usize>, Vec<String>)> = vec![];
    for time in schedule.get_item("times")?.try_iter()? {
        let t = clock_text(stamp, &zone, &time?.extract::<String>()?, false)?;
        let shift = t.beijing - t.day;
        let mut days = Vec::new();
        for day in schedule.get_item("weekdays")?.try_iter()? {
            days.push(day?.add(shift)?.rem(7)?.extract::<usize>()?);
        }
        days.sort_unstable();
        if let Some((_, times)) = groups.iter_mut().find(|(key, _)| key == &days) {
            times.push(t.text);
        } else {
            groups.push((days, vec![t.text]));
        }
    }
    let mut parts = Vec::new();
    for (days, mut times) in groups {
        times.sort();
        let names = ["一", "二", "三", "四", "五", "六", "日"];
        let days = days
            .into_iter()
            .map(|i| names[i])
            .collect::<Vec<_>>()
            .join("、");
        parts.push(format!("周{days} {}", times.join("、")));
    }
    let mut text = parts.join("；") + "（北京时间）";
    if zone == "America/New_York" {
        text.push_str("，随美股夏冬令时调整");
    }
    Ok(text)
}

fn market_windows(
    stamp: &Bound<'_, PyAny>,
    market: &str,
    windows: &Bound<'_, PyAny>,
) -> PyResult<String> {
    let us = market == "US";
    let exchange = if us {
        "America/New_York"
    } else {
        "Asia/Shanghai"
    };
    let mut tracks_us = false;
    let mut parts = Vec::new();
    let mut span = |start: &str, end: &str, zone: &str| -> PyResult<()> {
        tracks_us |= zone == "America/New_York";
        let a = clock_text(stamp, zone, start, false)?;
        let b = clock_text(stamp, zone, end, end < start)?;
        let overnight = if b.beijing > a.beijing { "次日 " } else { "" };
        parts.push(format!("{}–{overnight}{}", a.text, b.text));
        Ok(())
    };
    let ranges = if windows.is_truthy()? {
        windows.call_method1("get", (market,))?
    } else {
        windows.py().None().into_bound(windows.py())
    };
    if ranges.is_truthy()? {
        for row in ranges.try_iter()? {
            let row = row?;
            let tz = row.call_method1("get", ("timezone",))?;
            let zone = if tz.is_truthy()? {
                tz.extract::<String>()?
            } else {
                exchange.into()
            };
            span(
                &row.get_item("start")?.extract::<String>()?,
                &row.get_item("end")?.extract::<String>()?,
                &zone,
            )?;
        }
    } else {
        let defaults: &[(&str, &str)] = if us {
            &[("09:30", "16:00")]
        } else {
            &[("09:30", "11:30"), ("13:00", "15:00")]
        };
        for (start, end) in defaults {
            span(start, end, exchange)?;
        }
    }
    Ok(format!(
        "{} {}{}",
        if us { "美股" } else { "A 股" },
        parts.join("、"),
        if tracks_us {
            "（随夏冬令时调整）"
        } else {
            ""
        }
    ))
}

#[pyfunction]
pub fn monitor_start_message<'py>(
    monitor: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    markets: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = monitor.py();
    let plan = monitor.get_item("plan")?;
    let periods = PyString::new(py, "、").call_method1("join", (plan.get_item("periods")?,))?;
    let schedule = monitor.call_method1("get", ("schedule",))?;
    let stamp = monitor.call_method1("get", ("activated_at",))?;
    let stamp = if stamp.is_truthy()? {
        stamp
    } else {
        clock.call0()?
    };
    let interval = monitor.get_item("interval_seconds")?;
    let checking = if schedule.is_truthy()? {
        cadence(&schedule, &stamp)?
    } else {
        format!("每 {} 秒", interval.str()?)
    };
    let scope = plan.call_method1("get", ("scope", PyDict::new(py)))?;
    let windows = monitor.call_method1("get", ("session_windows",))?;
    let mut labels = Vec::new();
    for market in markets.call1((scope,))?.try_iter()? {
        labels.push(market_windows(
            &stamp,
            &market?.extract::<String>()?,
            &windows,
        )?);
    }
    let validity = monitor.call_method1("get", ("validity",))?;
    let mut lifetime = "一直有效".to_owned();
    if validity.is_truthy()? {
        let mode = validity.get_item("mode")?;
        if mode.eq("once")? {
            lifetime = "一次性，首次命中后失效".into();
        }
        if mode.eq("until")? {
            let value = validity.get_item("expires_at")?;
            let tz = py
                .import("zoneinfo")?
                .getattr("ZoneInfo")?
                .call1(("Asia/Shanghai",))?;
            let t = py
                .import("datetime")?
                .getattr("datetime")?
                .call_method1("fromtimestamp", (value, tz))?;
            lifetime = format!(
                "至 {}（北京时间）",
                t.call_method1("strftime", ("%Y-%m-%d %H:%M",))?.str()?
            );
        }
    }
    let out = PyDict::new(py);
    out.set_item("title", "NAS Market · 盯盘已启动")?;
    out.set_item("body",format!("监控：{}\n周期：{}\n检查频率：{checking}\n检查时段（北京时间）：{}\n有效期：{lifetime}",monitor.get_item("name")?.str()?,periods.str()?,labels.join(" / ")))?;
    Ok(out)
}
