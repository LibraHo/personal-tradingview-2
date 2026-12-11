use nas_market_storage::restart::{self, Status};
use pyo3::{prelude::*, types::PyBytes};
use std::path::PathBuf;

#[pyfunction]
pub fn opend_restart_check(py: Python<'_>, root: PathBuf) -> Option<&'static str> {
    // Use the SQLite implementation already loaded by this Python process,
    // including when the restart check is its first native database operation.
    if crate::history::bind_sqlite(py).is_err() {
        return Some("legacy-read");
    }
    match py.allow_threads(|| restart::status(&root)) {
        Status::Ready => None,
        Status::Orders => Some("仍有待处理订单或待补挂止损，请先处理后再重启 OpenD"),
        Status::Strategies => Some("请先停用监控策略，再重启 OpenD 登录"),
        Status::LegacyJson => Some("legacy-read"),
        Status::Unknown => Some("暂时无法确认交易任务状态，未执行 OpenD 重启"),
    }
}

#[cfg(unix)]
#[pyfunction]
pub fn opend_login_exchange<'py>(
    py: Python<'py>,
    path: PathBuf,
    request: &[u8],
    restart: bool,
) -> (bool, Option<Bound<'py, PyBytes>>) {
    use nas_market_trading::login_socket::{exchange, Failure};
    match py.allow_threads(|| exchange(&path, request, restart)) {
        Ok(line) => (false, Some(PyBytes::new(py, &line))),
        Err(Failure::NotConnected) => (true, None),
        Err(Failure::Unavailable) => (false, None),
    }
}
