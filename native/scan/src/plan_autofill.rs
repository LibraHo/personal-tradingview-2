//! An explicit fill only returns a patch. Never hold a database transaction during sampling or inference.
use crate::{
    ledger_input::ledger_validate_symbol, plan_fill::*, python_db::with_connection,
    settings::http_error,
};
use pyo3::{
    exceptions::{
        PyAttributeError, PyException, PyIndexError, PyKeyError, PyTypeError, PyValueError,
    },
    prelude::*,
    types::{PyDict, PyList, PyString, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
#[pyo3(signature=(host,url,token,agent_id,facts,blanks,protocol="openclaw"))]
pub fn plan_fill_agent<'py>(
    host: &Obj<'py>,
    url: &Obj<'py>,
    token: &Obj<'py>,
    agent_id: &Obj<'py>,
    facts: &Obj<'py>,
    blanks: Vec<String>,
    protocol: &str,
) -> PyResult<Bound<'py, PyDict>> {
    let py = host.py();
    let payload = PyDict::new(py);
    payload.set_item("facts", facts)?;
    payload.set_item("blanks", &blanks)?;
    let options = PyDict::new(py);
    if protocol != "openclaw" {
        options.set_item("protocol", protocol)?;
    }
    let response = host.call_method(
        "complete",
        (
            url,
            token,
            agent_id,
            include_str!("plan_fill_prompt.txt"),
            payload,
        ),
        Some(&options),
    )?;
    let parse = || -> PyResult<_> {
        let raw: String = response.extract()?;
        let mut content = raw.as_str();
        if let Some(rest) = content.strip_prefix("```") {
            content = if rest
                .get(..4)
                .is_some_and(|tag| tag.eq_ignore_ascii_case("json"))
            {
                &rest[4..]
            } else {
                rest
            };
            content = content.trim_start();
            if let Some(body) = content
                .strip_suffix('\n')
                .unwrap_or(content)
                .strip_suffix("```")
            {
                content = body.trim_end();
            }
        }
        let suggestions = host
            .getattr("Suggestions")?
            .call_method1("model_validate_json", (content,))?
            .call_method0("model_dump")?;
        let out = PyDict::new(py);
        for key in blanks {
            let value = suggestions.get_item(&key)?;
            if value.is_truthy()? {
                out.set_item(key, value)?;
            }
        }
        if out.is_empty() {
            return Err(PyValueError::new_err("empty suggestions"));
        }
        Ok(out)
    };
    parse().map_err(|err| {
        if err.is_instance_of::<PyValueError>(py)
            || err.is_instance_of::<PyIndexError>(py)
            || err.is_instance_of::<PyKeyError>(py)
            || err.is_instance_of::<PyTypeError>(py)
            || err.is_instance_of::<PyAttributeError>(py)
        {
            http_error(
                py,
                502,
                Some(if protocol == "openclaw" {
                    "OpenClaw 返回的填表内容无效，草稿已保留"
                } else {
                    "AI 返回的填表内容无效，草稿已保留"
                }),
            )
        } else {
            err
        }
    })
}

#[pyfunction]
pub fn plan_fill_suggest<'py>(
    host: &Obj<'py>,
    market: &str,
    body: &Obj<'py>,
    config: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = host.py();
    let symbol: String = body.getattr("symbol")?.extract()?;
    ledger_validate_symbol(py, &symbol, market)?;
    let details = body.getattr("details")?;
    if market != "CN" && details.getattr("strategy")?.eq("limit_up")? {
        return Err(http_error(py, 422, Some("打板条件仅适用于 A 股")));
    }
    let blanks = plan_fill_blanks(body)?;
    let url = config.get_item(1)?;
    let token = config.get_item(2)?;
    if url.is_truthy()? != token.is_truthy()? {
        return Err(http_error(
            py,
            503,
            Some("OpenClaw 配置不完整，请同时设置网关地址和凭证"),
        ));
    }
    let frames = PyList::empty(py);
    let (coverage, last_close) = if !blanks.is_empty()
        && !nas_market_trading::destination::protocol(&config.get_item(0)?.extract::<String>()?)
            .is_empty()
    {
        if !host
            .getattr("SYMBOL")?
            .call_method1("fullmatch", (&symbol,))?
            .is_truthy()?
        {
            return Err(http_error(py, 422, Some("当前行情源不支持这个标的的 K 线")));
        }
        let args = PyDict::new(py);
        args.set_item("symbol", symbol)?;
        args.set_item("period", body.getattr("period")?)?;
        args.set_item("mode", details.getattr("mode")?)?;
        let chart = host.getattr("Chart")?.call((), Some(&args))?;
        let higher = host
            .call_method1("reference_periods", (&chart,))?
            .get_item(1)?;
        let main = host.call_method1("sample", (&chart, chart.getattr("period")?, 80))?;
        if !main.get_item("bars")?.is_truthy()? {
            return Err(http_error(
                py,
                503,
                Some("计划主周期暂无有效 K 线，请刷新行情后重试"),
            ));
        }
        frames.append(main)?;
        for period in higher.try_iter()? {
            frames.append(host.call_method1("sample", (&chart, period?, 40))?)?;
        }
        plan_fill_coverage(
            &frames,
            host.getattr("COLUMNS")?
                .call_method1("index", ("close",))?
                .extract()?,
        )?
    } else {
        (PyList::empty(py), body.getattr("last_close")?)
    };
    let (patch, entry, stop, target, settlement) =
        plan_fill_fields(market, body, &last_close, blanks.clone(), frames.is_empty())?;
    let provider = config.get_item(0)?.extract::<String>()?;
    let source = if frames.is_empty() {
        "local"
    } else {
        let prices = PyTuple::new(py, [entry, stop, target, last_close])?;
        let fib = host.call_method1("fibonacci_for_frame", (frames.get_item(0)?,))?;
        let facts = plan_fill_facts(
            market,
            body,
            frames.as_any(),
            &host.getattr("COLUMNS")?,
            &fib,
            settlement,
            &prices,
        )?;
        let mut agent = config.get_item(3)?;
        if !agent.is_truthy()? {
            agent = PyString::new(py, "default").into_any();
        }
        let protocol = nas_market_trading::destination::protocol(&provider);
        let updates = if protocol == "openclaw" {
            host.call_method1("agent_text", (url, token, agent, facts, blanks))?
        } else {
            plan_fill_agent(host, &url, &token, &agent, facts.as_any(), blanks, protocol)?
                .into_any()
        };
        patch.call_method1("update", (updates,))?;
        provider.as_str()
    };
    plan_fill_settlement(&patch, settlement)?;
    let out = PyDict::new(py);
    out.set_item("source", source)?;
    out.set_item("fields", patch)?;
    out.set_item("coverage", coverage)?;
    Ok(out)
}

#[pyclass(frozen)]
pub struct PlanFillRequests {
    host: Py<PyAny>,
    connect: Py<PyAny>,
    storage: Py<PyAny>,
    now: Py<PyAny>,
    error: Py<PyAny>,
}
impl PlanFillRequests {
    fn transaction<'py, T>(
        &self,
        py: Python<'py>,
        op: impl FnOnce(&Obj<'py>, Obj<'py>, Obj<'py>) -> PyResult<T>,
    ) -> PyResult<T> {
        with_connection(self.connect.bind(py), |db| {
            let storage = self.storage.bind(py).call1((db,))?;
            op(db, storage.get_item(0)?, storage.get_item(1)?)
        })
    }
    fn claim<'py>(
        &self,
        py: Python<'py>,
        market: &str,
        symbol: &Obj<'py>,
        id: &str,
    ) -> PyResult<Obj<'py>> {
        let host = self.host.bind(py);
        let now = self.now.bind(py);
        let conflict = || http_error(py, 409, Some("填表请求编号已存在，请查看填表记录"));
        self.transaction(py,|db,path,timeout|{
            if !path.is_none(){
                let claim=host.call_method1("plan_fill_claim",(path,timeout,market,symbol,id,host.getattr("server_config")?,now,self.error.bind(py)))?;
                match claim.get_item(0)?.extract::<u16>()?{
                    200=>return claim.get_item(1),
                    409=>return Err(conflict()),
                    _=>{}
                }
            }
            db.call_method1("execute",("BEGIN IMMEDIATE",))?;
            let config=host.call_method1("active_config",(db,))?;
            let row=db.call_method1("execute",("INSERT OR IGNORE INTO plan_fill_runs (id,market,symbol,provider,started,status,error) VALUES(?,?,?,?,?,'running','')",
                (id,market,symbol,config.get_item(0)?,now.call0()?)))?;
            if !row.getattr("rowcount")?.is_truthy()? {return Err(conflict());}
            Ok(config)
        })
    }

    fn failure<'py>(
        &self,
        py: Python<'py>,
        err: PyErr,
        id: &str,
        message: &mut String,
    ) -> PyResult<Obj<'py>> {
        let host = self.host.bind(py);
        let code = if err.value(py).is_instance(&host.getattr("HTTPException")?)? {
            *message = err.value(py).getattr("detail")?.str()?.to_string();
            err.value(py).getattr("status_code")?.extract()?
        } else if err.is_instance_of::<PyException>(py) {
            *message = "填表服务处理失败".into();
            let args = PyDict::new(py);
            args.set_item(
                "exc_info",
                (err.get_type(py), err.value(py), err.traceback(py)),
            )?;
            host.getattr("logging")?
                .call_method1("getLogger", (host.getattr("__name__")?,))?
                .call_method("exception", ("Autofill request %s failed", id), Some(&args))?;
            500
        } else {
            return Err(err);
        };
        let public = http_error(py, code, Some(&format!("{message} · 请求编号 {id}")));
        public.set_cause(py, Some(err));
        Err(public)
    }
}

#[pymethods]
impl PlanFillRequests {
    #[new]
    fn new(
        host: Py<PyAny>,
        connect: Py<PyAny>,
        storage: Py<PyAny>,
        now: Py<PyAny>,
        error: Py<PyAny>,
    ) -> Self {
        Self {
            host,
            connect,
            storage,
            now,
            error,
        }
    }
    fn fill<'py>(&self, py: Python<'py>, market: &str, body: &Obj<'py>) -> PyResult<Obj<'py>> {
        let host = self.host.bind(py);
        let id: String = body.getattr("request_id")?.extract()?;
        let config = self.claim(py, market, &body.getattr("symbol")?, &id)?;
        let mut provider = config.get_item(0)?;
        let mut message = String::new();
        let result = host
            .call_method1("autofill", (market, body, &config))
            .and_then(|out| {
                provider = out.get_item("source")?;
                out.set_item("request_id", &id)?;
                Ok(out)
            })
            .or_else(|err| self.failure(py, err, &id, &mut message));
        let status = if result.is_ok() { "success" } else { "failed" };
        let now = self.now.bind(py);
        self.transaction(py,|db,path,timeout|{
            if !path.is_none() && provider.is_exact_instance_of::<PyString>(){
                host.call_method1("plan_fill_finish",(path,timeout,&id,status,provider,message,now,self.error.bind(py)))?;
            }else{
                db.call_method1("execute",("BEGIN IMMEDIATE",))?;
                db.call_method1("execute",("UPDATE plan_fill_runs SET status=?,provider=?,finished=?,error=? WHERE id=?",
                    (status,provider,now.call0()?,message,&id)))?;
            }
            Ok(())
        })?;
        result
    }

    #[pyo3(signature=(market,symbol,request_id,cutoff))]
    fn history<'py>(
        &self,
        py: Python<'py>,
        market: &str,
        symbol: Option<&str>,
        request_id: Option<&str>,
        cutoff: &str,
    ) -> PyResult<Bound<'py, PyDict>> {
        let symbol = symbol.filter(|s| !s.is_empty());
        if let Some(s) = symbol {
            ledger_validate_symbol(py, s, market)?;
        }
        let items = self.transaction(py, |db, path, timeout| {
            if !path.is_none() {
                let rows = self.host.bind(py).call_method1(
                    "plan_fill_history",
                    (
                        path,
                        timeout,
                        market,
                        symbol,
                        request_id,
                        self.error.bind(py),
                    ),
                )?;
                if !rows.is_none() {
                    return Ok(rows.downcast_into::<PyList>()?);
                }
            }
            db.call_method1("execute", ("BEGIN",))?;
            let mut query = String::from("SELECT * FROM plan_fill_runs WHERE market=?");
            let mut args = vec![market];
            for (clause, value) in [(" AND symbol=?", symbol), (" AND id=?", request_id)] {
                if let Some(v) = value.filter(|s| !s.is_empty()) {
                    query.push_str(clause);
                    args.push(v);
                }
            }
            query.push_str(" ORDER BY started DESC LIMIT 30");
            let rows = db.call_method1("execute", (query, args))?;
            let list = PyList::empty(py);
            for row in rows.try_iter()? {
                list.append(py.get_type::<PyDict>().call1((row?,))?)?;
            }
            Ok(list)
        })?;
        plan_fill_stale(&items, cutoff)?;
        let result = PyDict::new(py);
        result.set_item("items", items)?;
        Ok(result)
    }
}
