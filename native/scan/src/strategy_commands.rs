//! Strategy command admission and completion. Any market/account await is performed by the
//! TLS adapter; revalidate the captured configuration revision after that await.
use pyo3::{
    exceptions::{PyAttributeError, PySyntaxError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PySet},
};
type Obj<'py> = Bound<'py, PyAny>;
#[pyclass(frozen)]
pub struct StrategyCommands {
    store: Py<PyAny>,
    validator: Py<PyAny>,
    exception: Py<PyAny>,
}

impl StrategyCommands {
    fn error(&self, py: Python<'_>, status: u16, message: impl Into<String>) -> PyErr {
        match self.exception.bind(py).call1((status, message.into())) {
            Ok(error) => PyErr::from_value(error),
            Err(e) => e,
        }
    }
    fn map_value(&self, py: Python<'_>, e: PyErr, code: u16) -> PyErr {
        if e.is_instance_of::<PyValueError>(py) {
            match e.value(py).str() {
                Ok(s) => self.error(py, code, s.to_string()),
                Err(err) => err,
            }
        } else {
            e
        }
    }
    fn item<'py>(&self, sid: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = sid.py();
        self.store
            .bind(py)
            .call_method1("get", (sid,))
            .map_err(|e| self.map_value(py, e, 404))
    }
    fn id<'py>(&self, body: &Obj<'py>) -> PyResult<Obj<'py>> {
        Ok(body.call_method1("get", ("id", ""))?.str()?.into_any())
    }
    fn check_restart(&self, state: &Obj<'_>) -> PyResult<()> {
        match state.getattr("opend_restarting") {
            Ok(v) if v.is_truthy()? => {
                Err(self.error(state.py(), 400, "OpenD 正在重启登录，请稍后再启动策略"))
            }
            Err(e) if !e.is_instance_of::<PyAttributeError>(state.py()) => Err(e),
            _ => Ok(()),
        }
    }
}
#[pymethods]
impl StrategyCommands {
    #[new]
    fn new(store: Py<PyAny>, validator: Py<PyAny>, exception: Py<PyAny>) -> Self {
        Self {
            store,
            validator,
            exception,
        }
    }

    fn checked<'py>(&self, body: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = body.py();
        self.validator.bind(py).call1((body,)).map_err(|e| {
            if e.is_instance_of::<PyValueError>(py)
                || e.is_instance_of::<PySyntaxError>(py)
                || e.is_instance_of::<PyTypeError>(py)
            {
                match e.value(py).str() {
                    Ok(s) => self.error(py, 400, s.to_string()),
                    Err(err) => err,
                }
            } else {
                e
            }
        })
    }
    fn list<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let out = PyDict::new(py);
        out.set_item("strategies", self.store.bind(py).call_method0("list")?)?;
        Ok(out)
    }
    fn save<'py>(&self, body: &Obj<'py>) -> PyResult<Obj<'py>> {
        self.checked(body)?;
        self.store
            .bind(body.py())
            .call_method1("save", (body,))
            .map_err(|e| self.map_value(body.py(), e, 400))
    }
    fn events<'py>(&self, sid: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        self.item(sid)?;
        let out = PyDict::new(sid.py());
        out.set_item(
            "events",
            self.store.bind(sid.py()).call_method1("events", (sid,))?,
        )?;
        Ok(out)
    }
    fn delete<'py>(&self, body: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let sid = self.id(body)?;
        self.item(&sid)?;
        self.store.bind(sid.py()).call_method1("delete", (sid,))?;
        let result = PyDict::new(body.py());
        result.set_item("ok", true)?;
        Ok(result)
    }
    fn disarm<'py>(&self, body: &Obj<'py>) -> PyResult<Obj<'py>> {
        let sid = self.id(body)?;
        self.item(&sid)?;
        let store = self.store.bind(body.py());
        store.call_method1("disarm", (&sid,))?;
        store.call_method1("get", (&sid,))
    }
    fn begin_start<'py>(
        &self,
        body: &Obj<'py>,
        state: &Obj<'py>,
    ) -> PyResult<(Option<Obj<'py>>, Obj<'py>)> {
        let py = body.py();
        let sid = self.id(body)?;
        let current = self.item(&sid)?;
        if !body
            .call_method1("get", ("enabled",))?
            .is(&true.into_pyobject(py)?)
        {
            let value = self
                .store
                .bind(py)
                .call_method1("start", (sid, false))
                .map_err(|e| self.map_value(py, e, 400))?;
            return Ok((None, value));
        }
        self.check_restart(state)?;
        let config = current.get_item("config")?;
        Ok((Some((sid, current).into_pyobject(py)?.into_any()), config))
    }
    fn finish_start<'py>(
        &self,
        ticket: &Obj<'py>,
        baseline: &Obj<'py>,
        state: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let py = ticket.py();
        let sid = ticket.get_item(0)?;
        let current = ticket.get_item(1)?;
        self.check_restart(state)?;
        if baseline.call_method1("get", ("stale",))?.is_truthy()? {
            return Err(self.error(py, 400, "行情为缓存，暂不能启动监控"));
        }
        let store = self.store.bind(py);
        let commit = || -> PyResult<Obj<'py>> {
            if store
                .call_method1("get", (&sid,))?
                .get_item("revision")?
                .ne(current.get_item("revision")?)?
            {
                return Err(self.error(py, 400, "配置已变化，请重新启动"));
            }
            store.call_method1(
                "event",
                (
                    &sid,
                    "START",
                    "从当前收线开始监控，不补下历史订单",
                    baseline,
                ),
            )?;
            store.call_method1("start", (&sid, true, baseline))
        };
        commit().map_err(|e| self.map_value(py, e, 400))
    }
    fn begin_arm<'py>(&self, body: &Obj<'py>) -> PyResult<(Obj<'py>, Obj<'py>, Obj<'py>)> {
        let py = body.py();
        let sid = self.id(body)?;
        let current = self.item(&sid)?;
        if body.call_method1("get", ("confirm",))?.ne("ARM STRATEGY")? {
            return Err(self.error(py, 400, "请确认关闭网页后策略仍可在授权期限内自动下单"));
        }
        let account = body.call_method1("get", ("acc_id", ""))?.str()?.into_any();
        let env = body.call_method1("get", ("env",))?;
        if !PySet::new(py, ["REAL", "SIMULATE"])?.contains(&env)? {
            return Err(self.error(py, 400, "请选择交易环境"));
        }
        if !current.get_item("enabled")?.is_truthy()? {
            return Err(self.error(py, 400, "请先启动信号监控"));
        }
        if current
            .get_item("config")?
            .get_item("execution")?
            .get_item("session")?
            .ne("RTH")?
        {
            return Err(self.error(py, 400, "首版自动策略仅支持 RTH，其他时段可监控信号"));
        }
        let ticket = (sid, current, &account, &env).into_pyobject(py)?.into_any();
        Ok((ticket, account, env))
    }
    fn finish_arm<'py>(
        &self,
        ticket: &Obj<'py>,
        owner: &Obj<'py>,
        grant: &Obj<'py>,
        clock: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let py = ticket.py();
        let store = self.store.bind(py);
        let sid = ticket.get_item(0)?;
        let cap = clock.call0()?.add(600)?;
        let limit = grant.get_item("expires")?;
        let expiry = if limit.lt(&cap)? { limit } else { cap };
        if store
            .call_method1("get", (&sid,))?
            .get_item("revision")?
            .ne(ticket.get_item(1)?.get_item("revision")?)?
        {
            return Err(self.error(py, 400, "策略已修改，请重新确认授权"));
        }
        store
            .call_method1(
                "arm",
                (
                    &sid,
                    owner,
                    ticket.get_item(2)?,
                    ticket.get_item(3)?,
                    expiry,
                ),
            )
            .map_err(|e| self.map_value(py, e, 400))?;
        store.call_method1("get", (&sid,))
    }

    fn evaluate(
        slf: Py<Self>,
        body: Py<PyAny>,
        state: Py<PyAny>,
        host: Py<PyAny>,
        start: bool,
    ) -> crate::scan_io::ScanRequest {
        crate::scan_io::ScanRequest::new(move |io| async move {
            let (ticket, value) = Python::with_gil(|py| -> PyResult<_> {
                if start {
                    let (ticket, value) = slf.get().begin_start(body.bind(py), state.bind(py))?;
                    Ok((ticket.map(Bound::unbind), value.unbind()))
                } else {
                    Ok((None, slf.get().checked(body.bind(py))?.unbind()))
                }
            })?;
            if start && ticket.is_none() {
                return Ok(value);
            }
            let pending = Python::with_gil(|py| {
                let callback = host.bind(py).getattr("market_evaluate")?;
                if start {
                    callback.call1((value, true))
                } else {
                    callback.call1((value,))
                }
                .map(Bound::unbind)
            })?;
            let baseline = io
                .wait(pending)
                .await
                .map_err(|e| Python::with_gil(|py| slf.get().map_value(py, e, 400)))?;
            if let Some(ticket) = ticket {
                Python::with_gil(|py| {
                    slf.get()
                        .finish_start(ticket.bind(py), baseline.bind(py), state.bind(py))
                        .map(Bound::unbind)
                })
            } else {
                Ok(baseline)
            }
        })
    }

    fn authorize(
        slf: Py<Self>,
        body: Py<PyAny>,
        owner: Py<PyAny>,
        rpc: Py<PyAny>,
        clock: Py<PyAny>,
    ) -> crate::scan_io::ScanRequest {
        crate::scan_io::ScanRequest::new(move |io| async move {
            let (ticket, pending) = Python::with_gil(|py| -> PyResult<_> {
                let (ticket, account, env) = slf.get().begin_arm(body.bind(py))?;
                let request = rpc.call1(py, ("strategy_authorize", &owner, account, env))?;
                Ok((ticket.unbind(), request))
            })?;
            let grant = io.wait(pending).await?;
            Python::with_gil(|py| {
                slf.get()
                    .finish_arm(
                        ticket.bind(py),
                        owner.bind(py),
                        grant.bind(py),
                        clock.bind(py),
                    )
                    .map(Bound::unbind)
            })
        })
    }
}
