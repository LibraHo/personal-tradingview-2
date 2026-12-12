//! Shared journal operations for the FastAPI/embedded adapters. Use the direct
//! file store when the caller permits it, otherwise retain its exact connection.
use crate::{
    python_db::with_connection,
    review::{
        ledger_book, review_dashboard, review_days, review_rules, review_save_entry,
        review_save_rule,
    },
    review_db::{review_entry_db, review_merge_day, review_rule_db, review_rules_db},
    review_embedded::{
        review_dates, review_embedded_dashboard, review_embedded_days, review_embedded_export,
        review_init_db,
    },
    settings::http_error,
};
use pyo3::{prelude::*, types::PyDict};
use std::path::PathBuf;

type Obj<'py> = Bound<'py, PyAny>;

fn decode(py: Python<'_>, raw: String) -> PyResult<Obj<'_>> {
    py.import("json")?.call_method1("loads", (raw,))
}

fn saved(py: Python<'_>, (status, raw): (u16, String)) -> PyResult<Option<Obj<'_>>> {
    match status {
        0 => Ok(None),
        200 => decode(py, raw).map(Some),
        _ => Err(http_error(py, status, Some(&raw))),
    }
}

// Both stores merge against the row read *under* the writer lock. The file
// callback receives JSON while an embedded connection passes a Python object.
#[pyclass(frozen)]
struct MergeDay {
    model: Py<PyAny>,
    patch: Py<PyAny>,
}
#[pymethods]
impl MergeDay {
    #[pyo3(signature=(prior,body=None))]
    fn __call__<'py>(&self, prior: &Obj<'py>, body: Option<&Obj<'py>>) -> PyResult<Obj<'py>> {
        let py = prior.py();
        let old = if body.is_some() {
            prior.clone()
        } else {
            py.import("json")?.call_method1("loads", (prior,))?
        };
        let merged = review_merge_day(&old, self.patch.bind(py))?;
        let model = self
            .model
            .bind(py)
            .call_method1("model_validate", (merged,))?;
        if body.is_some() {
            Ok(model)
        } else {
            py.import("json")?
                .call_method1("dumps", (model.call_method0("model_dump")?,))
        }
    }
}

#[pyclass(frozen)]
pub struct ReviewJournal {
    connect: Py<PyAny>,
    path: Py<PyAny>,
    ledger: Py<PyAny>,
    annotate: Py<PyAny>,
    daily: Py<PyAny>,
    error: Py<PyAny>,
}
impl ReviewJournal {
    fn database<'py>(
        &self,
        py: Python<'py>,
        ledger: bool,
        operation: impl FnOnce(&Obj<'py>, Option<PathBuf>) -> PyResult<Obj<'py>>,
    ) -> PyResult<Obj<'py>> {
        with_connection(self.connect.bind(py), |db| {
            review_init_db(db)?;
            if ledger {
                self.ledger.bind(py).call_method1("schema", (db,))?;
            }
            let path = self.path.bind(py).call1((db,))?.extract()?;
            operation(db, path)
        })
    }
}

#[pymethods]
impl ReviewJournal {
    #[new]
    fn new(
        connect: Py<PyAny>,
        path: Py<PyAny>,
        ledger: Py<PyAny>,
        annotate: Py<PyAny>,
        daily: Py<PyAny>,
        error: Py<PyAny>,
    ) -> Self {
        Self {
            connect,
            path,
            ledger,
            annotate,
            daily,
            error,
        }
    }

    #[pyo3(signature=(market,day,weekly=false))]
    fn dashboard<'py>(
        &self,
        py: Python<'py>,
        market: &str,
        day: &str,
        weekly: bool,
    ) -> PyResult<Obj<'py>> {
        let dates = review_dates(py, day)?;
        let result = self.database(py, false, |db, path| {
            if let Some(path) = path {
                if let Some(raw) =
                    review_dashboard(py, path, market, dates.clone(), self.error.bind(py))?
                {
                    return decode(py, raw);
                }
            }
            Ok(review_embedded_dashboard(db, market, dates, self.annotate.bind(py))?.into_any())
        })?;
        if !weekly {
            return Ok(result);
        }
        let subset = PyDict::new(py);
        for key in [
            "market",
            "week_start",
            "week_end",
            "weekly",
            "previous_weekly",
            "stats",
        ] {
            subset.set_item(key, result.get_item(key)?)?;
        }
        Ok(subset.into_any())
    }

    #[pyo3(signature=(market,start=None,end=None,before=None,limit=20,single=false))]
    fn days<'py>(
        &self,
        py: Python<'py>,
        market: &str,
        start: Option<&str>,
        end: Option<&str>,
        before: Option<&str>,
        limit: usize,
        single: bool,
    ) -> PyResult<Obj<'py>> {
        for date in [start, end, before].into_iter().flatten() {
            review_dates(py, date)?;
        }
        let start = start.unwrap_or("2000-01-01");
        let end = if single {
            start
        } else {
            end.unwrap_or("2099-12-31")
        };
        let limit = if single { 1 } else { limit };
        if start > end {
            return Err(http_error(py, 422, Some("起始日期不能晚于结束日期")));
        }
        let before = before.unwrap_or("2100-01-01");
        let page = self.database(py, false, |db, path| {
            if let Some(path) = path {
                if let Some(raw) = review_days(
                    py,
                    path,
                    market,
                    start,
                    end,
                    before,
                    limit,
                    self.error.bind(py),
                )? {
                    return decode(py, raw);
                }
            }
            Ok(review_embedded_days(
                db,
                market,
                start,
                end,
                before,
                limit,
                self.annotate.bind(py),
            )?
            .into_any())
        })?;
        if !single {
            return Ok(page);
        }
        let rows = page.get_item("items")?;
        if !rows.is_truthy()? || rows.get_item(0)?.is_none() {
            return Err(http_error(py, 404, Some("此日期尚未复盘")));
        }
        rows.get_item(0)
    }

    #[pyo3(signature=(market,active=None))]
    fn rules<'py>(
        &self,
        py: Python<'py>,
        market: &str,
        active: Option<bool>,
    ) -> PyResult<Obj<'py>> {
        self.database(py, false, |db, path| {
            let out = PyDict::new(py);
            let result = match path {
                Some(path) => review_rules(py, path, market, self.error.bind(py), active)?,
                None => None,
            };
            let rows = match result {
                Some(raw) => decode(py, raw)?,
                None => review_rules_db(db, market, active)?.into_any(),
            };
            out.set_item("items", rows)?;
            Ok(out.into_any())
        })
    }

    #[pyo3(signature=(market,body,rule_id=None))]
    fn rule<'py>(
        &self,
        market: &str,
        body: &Obj<'py>,
        rule_id: Option<&str>,
    ) -> PyResult<Obj<'py>> {
        let py = body.py();
        let title = body
            .getattr("title")?
            .call_method0("strip")?
            .extract::<String>()?;
        if title.is_empty() {
            return Err(http_error(py, 422, Some("请输入交易纪律")));
        }
        with_connection(self.connect.bind(py), |db| {
            let (id, created, active, revision) = if let Some(id) = rule_id {
                (
                    id.to_owned(),
                    0.,
                    body.getattr("active")?.extract::<bool>()?,
                    body.getattr("revision")?,
                )
            } else {
                (
                    py.import("uuid")?
                        .call_method0("uuid4")?
                        .getattr("hex")?
                        .extract::<String>()?,
                    py.import("time")?.call_method0("time")?.extract::<f64>()?,
                    true,
                    0i64.into_pyobject(py)?.into_any(),
                )
            };
            review_init_db(db)?;
            self.ledger.bind(py).call_method1("schema", (db,))?;
            let path = self.path.bind(py).call1((db,))?;
            if !path.is_none() && revision.le(i64::MAX)? {
                let reply = review_save_rule(
                    py,
                    path.extract()?,
                    market,
                    &id,
                    &title,
                    created,
                    active,
                    revision.extract()?,
                    self.error.bind(py),
                )?;
                if let Some(result) = saved(py, reply)? {
                    return Ok(result);
                }
            }
            db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
            Ok(review_rule_db(db, market, &id, &title, created, active, &revision)?.into_any())
        })
    }

    #[pyo3(signature=(market,day,body,weekly=false,partial=false))]
    fn save<'py>(
        &self,
        market: &str,
        day: &str,
        body: &Obj<'py>,
        weekly: bool,
        partial: bool,
    ) -> PyResult<Obj<'py>> {
        let py = body.py();
        let merge = if partial {
            let kwargs = PyDict::new(py);
            kwargs.set_item("exclude_unset", true)?;
            let patch = body.call_method("model_dump", (), Some(&kwargs))?;
            if patch.len()? <= 1 && patch.contains("revision")? {
                return Err(http_error(py, 422, Some("请提供至少一个复盘字段")));
            }
            Bound::new(
                py,
                MergeDay {
                    model: self.daily.clone_ref(py),
                    patch: patch.unbind(),
                },
            )?
            .into_any()
        } else {
            py.None().into_bound(py)
        };
        let dates = review_dates(py, day)?;
        let date = if weekly { dates[1].as_str() } else { day };
        let value = self.database(py, true, |db, path| {
            let clock = py.import("time")?.getattr("time")?;
            let revision = body.getattr("revision")?;
            if let Some(path) = path {
                // Entry revisions are incremented inside the write transaction.
                if revision.lt(i64::MAX)? {
                    let raw = if partial {
                        String::new()
                    } else {
                        py.import("json")?
                            .call_method1("dumps", (body.call_method0("model_dump")?,))?
                            .extract()?
                    };
                    let reply = review_save_entry(
                        py,
                        path,
                        market,
                        date,
                        weekly,
                        revision.extract()?,
                        &raw,
                        merge.clone().unbind(),
                        clock.clone().unbind(),
                        self.error.bind(py),
                    )?;
                    if let Some(result) = saved(py, reply)? {
                        return Ok(result);
                    }
                }
            }
            db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
            review_entry_db(db, market, date, weekly, body, &merge, &clock)
        })?;
        if weekly {
            Ok(value)
        } else {
            self.annotate.bind(py).call1((value,))
        }
    }

    fn export<'py>(&self, py: Python<'py>, market: &str) -> PyResult<Obj<'py>> {
        self.database(py, true, |db, path| {
            let clock = py.import("time")?.getattr("time")?;
            if let Some(path) = path {
                if let Some(raw) = ledger_book(
                    py,
                    path,
                    market,
                    self.error.bind(py),
                    None,
                    None,
                    None,
                    0,
                    Some(clock.call0()?.extract()?),
                )? {
                    return decode(py, raw);
                }
            }
            Ok(review_embedded_export(
                db,
                market,
                &clock,
                &self.ledger.bind(py).getattr("export_book")?,
                self.annotate.bind(py),
            )?
            .into_any())
        })
    }
}
