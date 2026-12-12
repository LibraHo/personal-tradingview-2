//! Ordered OpenD handler registration and dispatch. Only payload decoding is delegated to SDK handlers.
use nas_market_opend::receive::HANDLERS;
use pyo3::{exceptions::PyRuntimeError, prelude::*, types::PyDict, PyTraverseError, PyVisit};
type Obj<'py> = Bound<'py, PyAny>;

struct Registry {
    check: Py<PyAny>,
    default: Py<PyAny>,
    is_push: Py<PyAny>,
    types: Vec<(u32, Py<PyAny>)>,
    handlers: Py<PyDict>,
}

#[pyclass]
pub struct OpenDHandlers(Option<Registry>);

impl OpenDHandlers {
    fn registry(&self) -> PyResult<&Registry> {
        self.0
            .as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("OpenD handlers released"))
    }
}
#[pymethods]
impl OpenDHandlers {
    #[new]
    pub fn new(sdk: &Obj<'_>, check: Py<PyAny>) -> PyResult<Self> {
        let handlers = PyDict::new(sdk.py());
        let mut types = Vec::with_capacity(HANDLERS.len());
        let default = sdk.call_method0("RspHandlerBase")?.unbind();
        for &(id, name) in HANDLERS {
            let class = sdk.getattr(name)?;
            handlers.set_item(id, class.call0()?)?;
            types.push((id, class.unbind()));
        }
        Ok(Self(Some(Registry {
            check,
            default,
            is_push: sdk
                .getattr("ProtoId")?
                .getattr("is_proto_id_push")?
                .unbind(),
            types,
            handlers: handlers.unbind(),
        })))
    }

    #[getter]
    fn cb_check_recv<'py>(&self, py: Python<'py>) -> PyResult<Py<PyAny>> {
        Ok(self.registry()?.check.clone_ref(py))
    }

    #[setter]
    fn set_cb_check_recv(&mut self, check: Py<PyAny>) -> PyResult<()> {
        self.0
            .as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("OpenD handlers released"))?
            .check = check;
        Ok(())
    }

    fn set_handler(&self, handler: &Obj<'_>) -> PyResult<i32> {
        let r = self.registry()?;
        for (id, class) in &r.types {
            if handler.is_instance(class.bind(handler.py()))? {
                r.handlers.bind(handler.py()).set_item(id, handler)?;
                return Ok(0);
            }
        }
        Ok(-1)
    }

    fn recv_func(&self, rsp_pb: &Obj<'_>, proto_id: &Obj<'_>) -> PyResult<()> {
        let r = self.registry()?;
        let py = proto_id.py();
        let check = r.check.bind(py);
        if !check.is_none()
            && !check.call0()?.is_truthy()?
            && r.is_push.bind(py).call1((proto_id,))?.is_truthy()?
        {
            return Ok(());
        }
        let handler = r
            .handlers
            .bind(py)
            .get_item(proto_id)?
            .unwrap_or_else(|| r.default.bind(py).clone());
        handler.call_method1("on_recv_rsp", (rsp_pb,))?;
        Ok(())
    }

    #[staticmethod]
    fn error_func(err_str: &Obj<'_>) -> PyResult<()> {
        err_str
            .py()
            .import("builtins")?
            .call_method1("print", (err_str,))?;
        Ok(())
    }

    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        if let Some(r) = &self.0 {
            visit.call(&r.check)?;
            visit.call(&r.handlers)?;
            visit.call(&r.default)?;
            visit.call(&r.is_push)?;
            for (_, kind) in &r.types {
                visit.call(kind)?;
            }
        }
        Ok(())
    }
    fn __clear__(&mut self) {
        self.0 = None;
    }
}
