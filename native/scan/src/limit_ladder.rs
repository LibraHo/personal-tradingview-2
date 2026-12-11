//! Summarize two daily limit-up cohorts; preserve original stock rows and order.
use pyo3::{
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString},
};
use std::collections::{BTreeMap, HashMap, HashSet};

struct Stock {
    code: String,
    streak: Option<i64>,
}

fn stocks(rows: &Bound<'_, PyList>, with_streak: bool) -> PyResult<Option<Vec<Stock>>> {
    let mut values = Vec::with_capacity(rows.len());
    for item in rows {
        let Ok(row) = item.downcast_exact::<PyDict>() else {
            return Ok(None);
        };
        let Some(code) = row.get_item("symbol")? else {
            return Ok(None);
        };
        if !code.is_exact_instance_of::<PyString>() {
            return Ok(None);
        }
        let Ok(code) = code.extract::<String>() else {
            return Ok(None);
        };
        let streak = if with_streak {
            match row.get_item("streak")?.filter(|v| !v.is_none()) {
                Some(v) if v.is_exact_instance_of::<PyInt>() => {
                    let Ok(n) = v.extract::<i64>() else {
                        return Ok(None);
                    };
                    if n == i64::MAX {
                        return Ok(None);
                    }
                    Some(n)
                }
                Some(_) => return Ok(None),
                None => None,
            }
        } else {
            None
        };
        values.push(Stock { code, streak });
    }
    Ok(Some(values))
}

#[pyfunction]
pub fn limit_ladder<'py>(
    py: Python<'py>,
    current: &Bound<'py, PyList>,
    previous: &Bound<'py, PyList>,
    broken: &Bound<'py, PyList>,
    definition: &str,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let (Some(today), Some(prior), Some(reopened)) = (
        stocks(current, true)?,
        stocks(previous, true)?,
        stocks(broken, false)?,
    ) else {
        return Ok(None);
    };
    let mut latest = HashMap::new();
    let mut grouped = BTreeMap::<i64, Vec<usize>>::new();
    let mut missing_today = 0;
    for (i, stock) in today.iter().enumerate() {
        latest.insert(&stock.code, stock.streak);
        if let Some(n) = stock.streak {
            grouped.entry(n).or_default().push(i);
        } else {
            missing_today += 1;
        }
    }
    let levels = PyList::empty(py);
    for (&height, indices) in grouped.iter().rev() {
        let members = PyList::empty(py);
        for &i in indices {
            members.append(current.get_item(i)?)?;
        }
        let level = PyDict::new(py);
        level.set_item("level", height)?;
        level.set_item("count", indices.len())?;
        level.set_item("stocks", members)?;
        levels.append(level)?;
    }
    let warnings = PyList::empty(py);
    let advances = PyList::empty(py);
    let missing_prior = prior.iter().filter(|s| s.streak.is_none()).count();
    if missing_today > 0 {
        warnings.append(format!("今日涨停池有 {missing_today} 只缺少连板天数，梯队仅列出有数据的股票，最高连板暂不可用。"))?;
    }
    if missing_prior + missing_today > 0 {
        warnings.append(format!("晋级统计需要前后两个交易日的连板天数，昨日缺少 {missing_prior} 只，今日缺少 {missing_today} 只。"))?;
    } else {
        let mut counts = BTreeMap::<i64, (usize, usize)>::new();
        for stock in &prior {
            if let Some(level) = stock.streak {
                let (denominator, success) = counts.entry(level).or_default();
                *denominator += 1;
                if latest.get(&stock.code).copied().flatten().unwrap_or(0) >= level + 1 {
                    *success += 1;
                }
            }
        }
        for (level, (total, success)) in counts {
            let group = PyDict::new(py);
            group.set_item("from", level)?;
            group.set_item("to", level + 1)?;
            group.set_item("denominator", total)?;
            group.set_item("success", success)?;
            group.set_item("rate", success as f64 / total as f64)?;
            advances.append(group)?;
        }
    }
    let failed = reopened
        .iter()
        .map(|s| &s.code)
        .filter(|s| !latest.contains_key(s))
        .collect::<HashSet<_>>()
        .len();
    let denominator = failed + latest.len();
    let out = PyDict::new(py);
    out.set_item("levels", levels)?;
    out.set_item(
        "max_streak",
        (missing_today == 0).then(|| grouped.last_key_value().map_or(0, |(&n, _)| n)),
    )?;
    out.set_item("promotion", advances)?;
    out.set_item("warnings", warnings)?;
    out.set_item("broken_count", failed)?;
    out.set_item("broken_denominator", denominator)?;
    out.set_item(
        "broken_rate",
        (denominator > 0).then(|| failed as f64 / denominator as f64),
    )?;
    out.set_item("definition", definition)?;
    Ok(Some(out))
}
