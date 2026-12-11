use nas_market_trading::Credentials;
use pyo3::prelude::*;
use std::path::PathBuf;

#[pyclass(frozen)]
pub struct OperatorCredentials(Credentials);

#[pymethods]
impl OperatorCredentials {
    #[new]
    fn new(py: Python<'_>, root: PathBuf) -> PyResult<Self> {
        Ok(Self(py.allow_threads(|| Credentials::open(&root))?))
    }
    fn setup_required(&self) -> PyResult<bool> {
        Ok(self.0.setup_required()?)
    }
    fn setup(&self, py: Python<'_>, code: &str, password: &str) -> PyResult<(u16, &'static str)> {
        Ok(py
            .allow_threads(|| self.0.setup(code, password))?
            .response())
    }
    fn verify(&self, py: Python<'_>, password: &str) -> PyResult<(u16, &'static str)> {
        Ok(py.allow_threads(|| self.0.verify(password))?.response())
    }
}
