//! A scan task only suspends at a host awaitable. The caller awaits it in
//! the original asyncio task, preserving cancellation, locks and ContextVars.
use pyo3::{exceptions::PyRuntimeError, prelude::*};
use std::{
    future::{poll_fn, Future},
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll, Waker},
};

type ResultValue = PyResult<Py<PyAny>>;
type Task = Pin<Box<dyn Future<Output = ResultValue> + Send + Sync>>;

#[derive(Clone, Default)]
pub struct Io(Arc<Mutex<Option<ResultValue>>>);

impl Io {
    pub async fn wait(&self, request: Py<PyAny>) -> ResultValue {
        let mut request = Some(request);
        poll_fn(|_| {
            let mut slot = self.0.lock().unwrap();
            if let Some(pending) = request.take() {
                *slot = Some(Ok(pending));
                Poll::Pending
            } else {
                Poll::Ready(slot.take().expect("host must resume with a result"))
            }
        })
        .await
    }
}

#[pyclass]
pub struct ScanRequest {
    io: Io,
    task: Option<Task>,
    started: bool,
}

impl ScanRequest {
    pub fn new<F: Future<Output = ResultValue> + Send + Sync + 'static>(
        build: impl FnOnce(Io) -> F,
    ) -> Self {
        let io = Io::default();
        let task = Box::pin(build(io.clone()));
        Self {
            io,
            task: Some(task),
            started: false,
        }
    }
}

#[pymethods]
impl ScanRequest {
    fn step(
        &mut self,
        value: &Bound<'_, PyAny>,
        failure: &Bound<'_, PyAny>,
    ) -> PyResult<(bool, Py<PyAny>)> {
        let mut task = self
            .task
            .take()
            .ok_or_else(|| PyRuntimeError::new_err("scan already finished"))?;
        if self.started {
            *self.io.0.lock().unwrap() = Some(if failure.is_none() {
                Ok(value.clone().unbind())
            } else {
                Err(PyErr::from_value(failure.clone()))
            });
        }
        self.started = true;
        // Only Io::wait can pend. No thread or independent runtime polls this future.
        match task.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(result) => Ok((true, result?)),
            Poll::Pending => {
                let pending = self
                    .io
                    .0
                    .lock()
                    .unwrap()
                    .take()
                    .ok_or_else(|| PyRuntimeError::new_err("scan suspended without I/O"))??;
                self.task = Some(task);
                Ok((false, pending))
            }
        }
    }
}
