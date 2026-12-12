//! Draft suggestions for both ledger entry points. No order or plan is written here.
use pyo3::{prelude::*, types::PyDict};

fn label(value: &Bound<'_, PyAny>) -> PyResult<String> {
    value.call_method1("__format__", ("g",))?.extract()
}

fn summary(group: &Bound<'_, PyAny>) -> PyResult<String> {
    let mut labels = Vec::new();
    for item in group.getattr("items")?.try_iter()? {
        let item = item?;
        let source: String = item.getattr("source")?.extract()?;
        let period: String = item.getattr("period")?.extract()?;
        let signal: String = item.getattr("signal")?.extract()?;
        let above = signal == "above";
        if source == "TREND" {
            let params = item.getattr("params")?;
            labels.push(format!(
                "{} {}（{} → {}）",
                period,
                if above {
                    "突破趋势线"
                } else {
                    "跌破趋势线"
                },
                label(&params.get_item("price1")?)?,
                label(&params.get_item("price2")?)?
            ));
            continue;
        }
        let text = match source.as_str() {
            "SIXPULSE" => format!(
                "至少 {} {}",
                label(&item.getattr("threshold")?)?,
                if signal == "reds" { "红" } else { "绿" }
            ),
            "MACD" => {
                if signal == "bullish" {
                    "DIF ≥ DEA".into()
                } else {
                    "DIF ≤ DEA".into()
                }
            }
            "PRICE" | "RSI" => format!(
                "{} {}",
                if above { "≥" } else { "≤" },
                label(&item.getattr("threshold")?)?
            ),
            _ => {
                let line = match item.getattr("line")?.extract::<String>()?.as_str() {
                    "upper" => "上轨",
                    "lower" => "下轨",
                    "mid" => "中轨",
                    _ => "该线",
                };
                format!(
                    "{}{line}",
                    if above {
                        "价格站上"
                    } else {
                        "价格跌破"
                    }
                )
            }
        };
        let name = match source.as_str() {
            "SIXPULSE" => "六脉",
            "PRICE" => "价格",
            other => other,
        };
        labels.push(format!("{period} {name} {text}"));
    }
    Ok(labels.join(if group.getattr("join")?.eq("all")? {
        "，且"
    } else {
        "，或"
    }))
}

#[pyfunction]
pub fn plan_fill_blanks(body: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    let details = body.getattr("details")?;
    let risk = details.getattr("risk")?;
    let mut blanks = Vec::new();
    for (name, value) in [
        ("title", details.getattr("title")?),
        ("entry_note", details.getattr("entry_note")?),
        ("exit_note", details.getattr("exit_note")?),
        ("risk_note", risk.getattr("note")?),
    ] {
        if !value.call_method0("strip")?.is_truthy()? {
            blanks.push(name.into());
        }
    }
    Ok(blanks)
}

fn settlement(market: &str, symbol: &str) -> &'static str {
    if market != "CN" {
        return "";
    }
    // The ledger has already accepted the exchange and six ASCII digits.
    if ["SH.60", "SH.68", "SZ.00", "SZ.30", "BJ."]
        .iter()
        .any(|prefix| symbol.starts_with(prefix))
    {
        "普通 A 股实行 T+1。当日买入的股票最早下一交易日可卖；盘中退出仅适用于已有可卖数量。"
    } else {
        "请核对该品种的回转交易规则及已有可卖数量。普通 A 股当日新买股份最早下一交易日可卖，部分 ETF 支持当日回转。"
    }
}

type Suggestions<'py> = (
    Bound<'py, PyDict>,
    Bound<'py, PyAny>,
    Bound<'py, PyAny>,
    Bound<'py, PyAny>,
    &'static str,
);

#[pyfunction]
pub fn plan_fill_fields<'py>(
    market: &str,
    body: &Bound<'py, PyAny>,
    last_close: &Bound<'py, PyAny>,
    blanks: Vec<String>,
    local: bool,
) -> PyResult<Suggestions<'py>> {
    let py = body.py();
    let fields = PyDict::new(py);
    let details = body.getattr("details")?;
    let risk = details.getattr("risk")?;
    let strategy: String = details.getattr("strategy")?.extract()?;
    let board = strategy == "limit_up";
    let symbol: String = body.getattr("symbol")?.extract()?;
    let mut entry = risk.getattr("entry_price")?;
    if !board && entry.is_none() && !last_close.is_none() {
        entry = last_close.call_method1("__round__", (8,))?;
        fields.set_item("entry_price", &entry)?;
    }
    let levels = details.getattr("levels")?;
    let mut stop = body.getattr("stop")?;
    let mut target = levels.getattr("take_profit")?;
    if !board && entry.is_truthy()? {
        let price: f64 = entry.extract()?;
        let buy = body.getattr("side")?.eq("BUY")?;
        let mut support: Option<(f64, &str, f64)> = None;
        let mut profit: Option<(f64, f64)> = None;
        for (key, name) in [
            ("previous_low", "前低"),
            ("platform_low", "平台下沿"),
            ("previous_high", "前高"),
            ("platform_high", "平台上沿"),
        ] {
            let Some(value) = levels.getattr(key)?.extract::<Option<f64>>()? else {
                continue;
            };
            let distance = (value - price).abs();
            if if buy { value < price } else { value > price } {
                let candidate = (distance, name, value);
                if support.is_none_or(|v| candidate < v) {
                    support = Some(candidate);
                }
            } else if value != price {
                let candidate = (distance, value);
                if profit.is_none_or(|v| candidate < v) {
                    profit = Some(candidate);
                }
            }
        }
        if stop.is_none() && !risk.getattr("defense_reference")?.is_truthy()? {
            if let Some((_, name, price)) = support {
                stop = price.into_pyobject(py)?.into_any();
                fields.set_item("stop", &stop)?;
                fields.set_item("defense_source", format!("{name} · 固定价"))?;
            }
        }
        if target.is_none() {
            if let Some((_, price)) = profit {
                target = price.into_pyobject(py)?.into_any();
                fields.set_item("take_profit", &target)?;
            }
        }
    }
    let quantity = risk.getattr("qty")?;
    if !body.getattr("size")?.is_truthy()? && quantity.is_truthy()? {
        fields.set_item("size", format!("计划 {} 股", label(&quantity)?))?;
    }
    if local {
        for blank in blanks {
            let text = match blank.as_str() {
                "title" => format!(
                    "{symbol} · {} {}",
                    body.getattr("period")?,
                    if board {
                        "打板计划"
                    } else {
                        "交易计划"
                    }
                ),
                "entry_note" => {
                    let group = details.getattr("entry")?;
                    let mut text = match strategy.as_str() {
                        "news" => {
                            "核对消息来源、发布时间和公告原文，确认与标的相关后再评估入场。".into()
                        }
                        "other" => "待填写自定义触发条件及确认方式。".into(),
                        "limit_up" => "首封时核对封单和板块跟随；若已炸板，等回封再评估。".into(),
                        _ if group.getattr("items")?.is_truthy()? => {
                            format!("观察{}。", summary(&group)?)
                        }
                        _ => "触发条件待确认，确认前保持观察。".into(),
                    };
                    if !board && entry.is_truthy()? {
                        text.push_str(&format!(" 入场参考 {}。", label(&entry)?));
                    }
                    text
                }
                "exit_note" => {
                    let group = details.getattr("exit")?;
                    let mut text = if board {
                        "回封失败或封单持续减弱时放弃排板；已成交部分按可卖时段复核退出条件。"
                            .into()
                    } else if group.getattr("items")?.is_truthy()? {
                        format!("出现{}时复核退出安排。", summary(&group)?)
                    } else {
                        "退出条件待确认。".into()
                    };
                    for (name, value) in [("防守", &stop), ("止盈", &target)] {
                        if !board && value.is_truthy()? {
                            text.push_str(&format!(" {name}参考 {}。", label(value)?));
                        }
                    }
                    text
                }
                "risk_note" => if board {
                    "记录开板次数、回封时间和次日流动性，排板时考虑无法成交或撤单的情况。"
                } else {
                    "留意跳空越过防守位的情况，成交价可能与计划点位有差异。"
                }
                .into(),
                _ => continue,
            };
            fields.set_item(blank, text)?;
        }
    }
    Ok((fields, entry, stop, target, settlement(market, &symbol)))
}

#[pyfunction]
pub fn plan_fill_settlement(fields: &Bound<'_, PyDict>, settlement: &str) -> PyResult<()> {
    if settlement.is_empty() {
        return Ok(());
    }
    if let Some(note) = fields.get_item("exit_note")? {
        for phrase in ["T+1", "下一交易日", "回转交易规则"] {
            if note.contains(phrase)? {
                return Ok(());
            }
        }
        let end = 4999isize - settlement.chars().count() as isize;
        let prefix = note.get_item(pyo3::types::PySlice::new(note.py(), 0, end, 1))?;
        fields.set_item("exit_note", prefix.add(" ")?.add(settlement)?)?;
    }
    Ok(())
}

use crate::{history::bind_sqlite, history_write::sqlite_error};
use nas_market_storage::plan_fill as journal;
use std::path::PathBuf;

#[pyfunction]
pub fn plan_fill_claim(
    py: Python<'_>,
    path: PathBuf,
    timeout: u64,
    market: &str,
    symbol: &str,
    id: &str,
    server: Py<PyAny>,
    now: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<(u16, Option<[String; 4]>)> {
    bind_sqlite(py)?;
    let claim = py
        .allow_threads(|| {
            journal::claim(
                &path,
                timeout,
                market,
                symbol,
                id,
                || Python::with_gil(|py| server.call0(py)?.extract(py)),
                || Python::with_gil(|py| now.call0(py)?.extract(py)),
            )
        })
        .map_err(|e| sqlite_error(error, e))??;
    Ok(match claim {
        journal::Claim::Started(config) => (200, Some(config)),
        journal::Claim::Duplicate => (409, None),
        journal::Claim::Legacy => (0, None),
    })
}

#[pyfunction]
pub fn plan_fill_finish(
    py: Python<'_>,
    path: PathBuf,
    timeout: u64,
    id: &str,
    status: &str,
    provider: &str,
    message: &str,
    now: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        journal::finish(&path, timeout, id, status, provider, message, || {
            Python::with_gil(|py| now.call0(py)?.extract(py))
        })
    })
    .map_err(|e| sqlite_error(error, e))?
}

#[pyfunction]
#[pyo3(signature=(path,timeout,market,symbol,id,error))]
pub fn plan_fill_history<'py>(
    py: Python<'py>,
    path: PathBuf,
    timeout: u64,
    market: &str,
    symbol: Option<&str>,
    id: Option<&str>,
    error: &Bound<'_, PyAny>,
) -> PyResult<Option<Bound<'py, pyo3::types::PyList>>> {
    bind_sqlite(py)?;
    let Some(table) = py
        .allow_threads(|| journal::history(&path, timeout, market, symbol, id))
        .map_err(|e| sqlite_error(error, e))?
    else {
        return Ok(None);
    };
    let items = pyo3::types::PyList::empty(py);
    for row in table.rows {
        let item = PyDict::new(py);
        for (name, value) in table.names.iter().zip(row) {
            item.set_item(name, crate::job_store::cell(py, value)?)?;
        }
        items.append(item)?;
    }
    Ok(Some(items))
}

#[pyfunction]
pub fn plan_fill_stale(rows: &Bound<'_, pyo3::types::PyList>, cutoff: &str) -> PyResult<()> {
    for row in rows.iter() {
        if row.get_item("status")?.eq("running")? && row.get_item("started")?.lt(cutoff)? {
            row.set_item("status", "unknown")?;
            row.set_item("error", "服务尚未记录完成结果，可重新查询")?;
        }
    }
    Ok(())
}

/// Keep every frame in request order, including an empty or stale higher period.
#[pyfunction]
pub fn plan_fill_coverage<'py>(
    frames: &Bound<'py, pyo3::types::PyList>,
    close_index: usize,
) -> PyResult<(Bound<'py, pyo3::types::PyList>, Bound<'py, PyAny>)> {
    let result = frame_coverage(frames)?;
    let first = frames.get_item(0)?.get_item("bars")?;
    Ok((result, first.get_item(-1)?.get_item(close_index)?))
}

pub(super) fn frame_coverage<'py>(
    frames: &Bound<'py, pyo3::types::PyList>,
) -> PyResult<Bound<'py, pyo3::types::PyList>> {
    let py = frames.py();
    let result = pyo3::types::PyList::empty(py);
    for frame in frames.iter() {
        let row = PyDict::new(py);
        let bars = frame.get_item("bars")?;
        for key in ["period", "mode"] {
            row.set_item(key, frame.get_item(key)?)?;
        }
        let n = bars.len()?;
        row.set_item("count", n)?;
        row.set_item(
            "last",
            if n > 0 {
                bars.get_item(n - 1)?.get_item(0)?
            } else {
                py.None().into_bound(py)
            },
        )?;
        row.set_item("stale", frame.get_item("stale")?)?;
        row.set_item("issue", frame.call_method1("get", ("issue",))?)?;
        result.append(row)?;
    }
    Ok(result)
}

#[pyfunction]
pub fn plan_fill_facts<'py>(
    market: &str,
    body: &Bound<'py, PyAny>,
    frames: &Bound<'py, PyAny>,
    columns: &Bound<'py, PyAny>,
    fibonacci: &Bound<'py, PyAny>,
    settlement: &str,
    prices: &Bound<'py, pyo3::types::PyTuple>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = body.py();
    let out = PyDict::new(py);
    let details = body.getattr("details")?;
    out.set_item("symbol", body.getattr("symbol")?)?;
    out.set_item("market", market)?;
    for key in ["period", "side"] {
        out.set_item(key, body.getattr(key)?)?;
    }
    out.set_item("strategy", details.getattr("strategy")?)?;
    let except = PyDict::new(py);
    except.set_item("exclude", pyo3::types::PySet::new(py, ["id"])?)?;
    for key in ["entry", "exit"] {
        let group = details.getattr(key)?;
        let content = PyDict::new(py);
        content.set_item("join", group.getattr("join")?)?;
        let items = pyo3::types::PyList::empty(py);
        for condition in group.getattr("items")?.try_iter()? {
            items.append(condition?.call_method("model_dump", (), Some(&except))?)?;
        }
        content.set_item("items", items)?;
        out.set_item(key, content)?;
    }
    out.set_item(
        "levels",
        details.getattr("levels")?.call_method0("model_dump")?,
    )?;
    out.set_item("settlement", settlement)?;
    out.set_item("ohlcv_columns", columns)?;
    out.set_item("frames", frames)?;
    out.set_item("fibonacci", fibonacci)?;
    out.set_item(
        "timezone",
        if market == "CN" {
            "Asia/Shanghai"
        } else {
            "America/New_York"
        },
    )?;
    for (i, key) in ["entry_price", "stop", "take_profit", "last_close"]
        .iter()
        .enumerate()
    {
        out.set_item(*key, prices.get_item(i)?)?;
    }
    Ok(out)
}
