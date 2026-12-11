//! Own the isolated interpreter from spawn through exit, including concurrent pipe I/O.
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(3);

#[cfg(unix)]
fn isolate(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // After fork the process may only call async-signal-safe functions before exec.
    unsafe {
        command.pre_exec(|| {
            for (resource, limit) in [
                (libc::RLIMIT_AS, 128 * 1024 * 1024),
                (libc::RLIMIT_CPU, 2),
                (libc::RLIMIT_FSIZE, 0),
            ] {
                let value = libc::rlimit {
                    rlim_cur: limit,
                    rlim_max: limit,
                };
                if libc::setrlimit(resource, &value) != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
}
#[cfg(not(unix))]
fn isolate(_: &mut Command) {}

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        // Also reap the interpreter on a pipe or polling error.
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

enum Outcome {
    Output(Vec<u8>),
    Timeout,
    Failed,
}

fn execute(program: PathBuf, worker: PathBuf, input: Vec<u8>) -> io::Result<Outcome> {
    let mut command = Command::new(program);
    command
        .args(["-I", "-S"])
        .arg(worker)
        .env_clear()
        .env("PYTHONIOENCODING", "utf-8")
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    isolate(&mut command);
    let mut child = Worker(command.spawn()?);
    let deadline = Instant::now() + DEADLINE;
    let mut stdin = child.0.stdin.take().unwrap();
    let mut stdout = child.0.stdout.take().unwrap();
    thread::scope(|scope| {
        let writer = thread::Builder::new()
            .name("indicator-input".into())
            .spawn_scoped(scope, move || stdin.write_all(&input))?;
        // The interpreter can return more than a pipe's capacity before exiting.
        let reader = match thread::Builder::new()
            .name("indicator-output".into())
            .spawn_scoped(scope, move || {
                let mut bytes = Vec::new();
                stdout.read_to_end(&mut bytes)?;
                Ok::<_, io::Error>(bytes)
            }) {
            Ok(handle) => handle,
            Err(e) => {
                let _ = child.0.kill();
                return Err(e);
            }
        };
        let status = loop {
            match child.0.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        child.0.kill()?;
                        child.0.wait()?;
                        break None;
                    }
                    thread::sleep(remaining.min(Duration::from_millis(2)));
                }
                Err(e) => {
                    let _ = child.0.kill();
                    return Err(e);
                }
            }
        };
        let Some(status) = status else {
            return Ok(Outcome::Timeout);
        };
        if !status.success() {
            return Ok(Outcome::Failed);
        }
        if let Err(e) = writer
            .join()
            .map_err(|_| io::Error::other("indicator input thread stopped"))?
        {
            // An interpreter that exits early may close stdin before consuming the request.
            if e.kind() != io::ErrorKind::BrokenPipe {
                return Err(e);
            }
        }
        Ok(Outcome::Output(reader.join().map_err(|_| {
            io::Error::other("indicator output thread stopped")
        })??))
    })
}

#[pyfunction]
pub fn indicator_worker(
    py: Python<'_>,
    interpreter: PathBuf,
    worker: PathBuf,
    input: Vec<u8>,
) -> PyResult<Bound<'_, PyBytes>> {
    match py.allow_threads(|| execute(interpreter, worker, input))? {
        Outcome::Output(bytes) => Ok(PyBytes::new(py, &bytes)),
        Outcome::Timeout => Err(PyValueError::new_err("Python 指标运行超时（3 秒）")),
        Outcome::Failed => Err(PyValueError::new_err("Python 指标进程异常或达到资源限制")),
    }
}
