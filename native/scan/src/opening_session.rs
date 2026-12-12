//! Opening range request, source-specific cache and confirmation window for both equity markets.
use crate::settings::http_error;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict};

type Obj<'py> = Bound<'py, PyAny>;
fn now<'py>(app: &Obj<'py>) -> PyResult<Obj<'py>> {
    app.getattr("time")?.call_method0("time")
}
fn provider<'py>(app: &Obj<'py>, symbol: &str) -> PyResult<Obj<'py>> {
    app.getattr("market_data")?
        .call_method1("for_market", (symbol,))?
        .getattr("provider")
}
pub(super) fn copy_fields<'py>(input: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(input.py());
    for key in input.call_method0("keys")?.try_iter()? {
        let key = key?;
        out.set_item(&key, input.get_item(&key)?)?;
    }
    Ok(out)
}

#[pyclass]
pub struct OpeningSession {
    app: Py<PyAny>,
    #[pyo3(get)]
    symbol: String,
    #[pyo3(get)]
    day: String,
    today: String,
    times: Py<PyAny>,
    cache_key: String,
    label: Py<PyAny>,
    cached: Py<PyAny>,
}

#[pymethods]
impl OpeningSession {
    #[new]
    #[pyo3(signature=(app,symbol,date=None))]
    fn new<'py>(app: Obj<'py>, symbol: &str, date: Option<&str>) -> PyResult<Self> {
        let py = app.py();
        let prepare = || -> PyResult<_> {
            let sym: String = app
                .call_method1("validate", (symbol, "5m", "regular"))?
                .get_item(0)?
                .extract()?;
            let zone = app.getattr(if sym.starts_with("US.") {
                "ET"
            } else {
                "CN_TZ"
            })?;
            let today = app
                .getattr("datetime")?
                .call_method1("fromtimestamp", (now(&app)?, zone))?
                .call_method0("date")?
                .str()?
                .to_string();
            let day = date.filter(|v| !v.is_empty()).unwrap_or(&today).to_owned();
            if app
                .getattr("re")?
                .call_method1("fullmatch", (r"\d{4}-\d{2}-\d{2}", &day))?
                .is_none()
            {
                return Err(PyValueError::new_err("日期格式应为 YYYY-MM-DD"));
            }
            let times = app.call_method1("range_times", (&sym, &day))?;
            let open = times.get_item("open_at")?;
            if open.gt(now(&app)?.add(86400)?)?
                || open.lt(now(&app)?.sub(app.getattr("HISTORY_LOOKBACK_DAYS")?.mul(86400)?)?)?
            {
                return Err(PyValueError::new_err("日期超出可查询范围"));
            }
            Ok((sym, today, day, times))
        };
        let (symbol, today, day, times) = prepare().map_err(|e| {
            if e.is_instance_of::<PyValueError>(py) {
                http_error(py, 400, Some(&e.value(py).to_string()))
            } else {
                e
            }
        })?;
        Ok(Self {
            app: app.unbind(),
            symbol,
            today,
            day,
            times: times.unbind(),
            cache_key: String::new(),
            label: py.None(),
            cached: py.None(),
        })
    }
    fn forming<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyDict>>> {
        let times = self.times.bind(py);
        if !now(self.app.bind(py))?.lt(times.get_item("confirmed_at")?.add(2)?)? {
            return Ok(None);
        }
        Ok(Some(self.status(
            py,
            "forming",
            "等待常规开盘后5分钟收线",
        )?))
    }
    fn lock<'py>(&mut self, py: Python<'py>) -> PyResult<Obj<'py>> {
        let app = self.app.bind(py);
        let scope = app.call_method1("scope_for", (&self.symbol,))?;
        self.cache_key = format!(
            "opening-range.{}.{}.{}",
            scope.str()?,
            self.symbol,
            self.day
        );
        let lock = app.getattr("asyncio")?.call_method0("Lock")?;
        app.getattr("fetch_locks")?.call_method1(
            "setdefault",
            ((&self.symbol, "opening-range", &self.day), lock),
        )
    }
    fn read(slf: Py<Self>) -> crate::scan_io::ScanRequest {
        crate::scan_io::ScanRequest::new(move |io| async move {
            let cached = Python::with_gil(|py| -> PyResult<_> {
                Ok(slf
                    .borrow_mut(py)
                    .cached(py)?
                    .map(|reply| reply.into_any().unbind()))
            })?;
            if let Some(reply) = cached {
                return Ok(reply);
            }
            let pending = Python::with_gil(|py| {
                let session = slf.borrow(py);
                let app = session.app.bind(py);
                let history = app.getattr("market_data")?.getattr("opening_five")?;
                app.getattr("asyncio")?
                    .call_method1("to_thread", (history, &session.symbol, &session.day))
                    .map(Bound::unbind)
            });
            let rows = match pending {
                Ok(wait) => io.wait(wait).await,
                Err(e) => Err(e),
            };
            Python::with_gil(|py| {
                let session = slf.borrow(py);
                let result = rows.and_then(|data| session.select(py, data.bind(py)));
                let reply = match result {
                    Ok(result) => session.finish(py, &result)?,
                    Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
                        session.failed(py, e.value(py).as_any())?
                    }
                    Err(e) => return Err(e),
                };
                Ok(reply.into_any().unbind())
            })
        })
    }

    fn cached<'py>(&mut self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyDict>>> {
        let app = self.app.bind(py);
        let saved = app.call_method1("public_setting", (&self.cache_key,))?;
        self.cached = if saved.is_none() {
            py.None()
        } else {
            app.getattr("json")?
                .call_method1("loads", (saved,))?
                .unbind()
        };
        let feed = provider(app, &self.symbol)?;
        let default = app
            .getattr("os")?
            .call_method1("getenv", ("OPENING_RANGE_BAR_LABEL", "end"))?;
        self.label = py
            .import("builtins")?
            .call_method1("getattr", (feed, "bar_label", default))?
            .unbind();
        let record = self.cached.bind(py);
        if !record.is_truthy()? {
            return Ok(None);
        }
        let ttl =
            if record.call_method1("get", ("status",))?.eq("missing")? && self.today == self.day {
                30
            } else {
                900
            };
        if record
            .call_method1("get", ("label",))?
            .eq(self.label.bind(py))?
            && now(app)?
                .sub(record.call_method1("get", ("checked", 0))?)?
                .lt(ttl)?
        {
            return Ok(Some(self.cached_reply(py, None)?));
        }
        Ok(None)
    }
    fn select<'py>(&self, py: Python<'py>, rows: &Obj<'py>) -> PyResult<Obj<'py>> {
        self.app.bind(py).call_method1(
            "select_opening_range",
            (rows, &self.symbol, self.times.bind(py), self.label.bind(py)),
        )
    }
    fn failed<'py>(&self, py: Python<'py>, error: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let record = self.cached.bind(py);
        if record.is_truthy()?
            && record.call_method1("get", ("status",))?.eq("ready")?
            && record
                .call_method1("get", ("label",))?
                .eq(self.label.bind(py))?
        {
            return self.cached_reply(py, Some(error));
        }
        Err(http_error(
            py,
            503,
            Some(&format!("开盘5分钟行情暂不可用：{}", error.str()?)),
        ))
    }
    fn finish<'py>(&self, py: Python<'py>, result: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let record = if result.is_truthy()? {
            result.clone().downcast_into::<PyDict>()?
        } else {
            self.status(py, "missing", "当天尚未取得开盘5分钟行情，休市日不画线")?
        };
        let app = self.app.bind(py);
        record.set_item("checked", now(app)?)?;
        record.set_item("label", self.label.bind(py))?;
        let encoded = app.getattr("json")?.call_method1("dumps", (&record,))?;
        app.call_method1("public_setting", (&self.cache_key, encoded))?;
        let reply = record.copy()?;
        reply.set_item("source", provider(app, &self.symbol)?.getattr("source_id")?)?;
        reply.set_item("stale", false)?;
        Ok(reply)
    }
}

impl OpeningSession {
    fn status<'py>(
        &self,
        py: Python<'py>,
        status: &str,
        message: &str,
    ) -> PyResult<Bound<'py, PyDict>> {
        let data = copy_fields(self.times.bind(py))?;
        data.set_item("symbol", &self.symbol)?;
        data.set_item("status", status)?;
        data.set_item("message", message)?;
        Ok(data)
    }
    fn cached_reply<'py>(
        &self,
        py: Python<'py>,
        error: Option<&Obj<'py>>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let data = copy_fields(self.cached.bind(py))?;
        data.set_item("source", "nas_cache")?;
        data.set_item("stale", error.is_some())?;
        if let Some(e) = error {
            data.set_item("error", e.str()?)?;
        }
        Ok(data)
    }
}
