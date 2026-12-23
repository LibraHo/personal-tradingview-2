//! Container entry point for the chart and TLS trading services on Linux.
use std::env;
use std::io;
use std::os::unix::fs::PermissionsExt;
mod agent_settings;
mod analysis_http;
mod canonical_reads;
mod analysis_read;
mod archive_status;
mod api_inventory;
mod broker_command;
mod broker_read;
mod cache_status;
mod chart_cache;
mod chart_cache_opening;
mod chart_command;
mod chart_fibonacci;
mod chart_http;
mod chart_indicators;
mod chart_stream;
mod drawing_routes;
mod drawing_value;
mod drawing_workspace;
mod health;
mod http_reply;
mod ledger_edits;
mod ledger_autofill;
mod ledger_import;
mod ledger_routes;
mod legacy_json;
mod market_forward;
mod market_read;
mod radar_cache;
mod market_stream;
mod monitor_input;
mod monitor_read;
mod monitor_write;
mod notification_backlog;
mod notification_edits;
mod notification_routes;
mod operator_tokens;
mod plan_model;
mod public_settings;
mod report_archive;
mod review_edits;
mod review_input;
mod review_form;
mod review_routes;
mod scanner;
mod scanner_jobs;
mod scanner_plans;
mod scanner_results;
mod scanner_tokens;
mod scanner_worker;
mod static_files;
mod trade_http;
mod symbol_names;
mod symbol_search;
mod watchlists;
use std::process::{Child, Command, ExitCode};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static STOP: AtomicBool = AtomicBool::new(false);
const POLL: Duration = Duration::from_millis(100);

extern "C" fn stopping(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn watch_signals() -> io::Result<()> {
    // Only a lock-free flag is touched in the signal handler. POSIX exec
    // resets caught signal dispositions in each service process.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = stopping as *const () as libc::sighandler_t;
    unsafe {
        libc::sigemptyset(&mut action.sa_mask);
        for signal in [libc::SIGINT, libc::SIGTERM] {
            if libc::sigaction(signal, &action, std::ptr::null_mut()) == -1 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

fn service(trading: bool) -> Command {
    let mut command = Command::new("python3");
    command.args([
        "-m",
        "app.transport",
        if trading { "trade" } else { "chart" },
    ]);
    command
}

fn shutdown(children: &mut [Child], timeout: Duration) -> io::Result<()> {
    let mut failure = None;
    for child in &mut *children {
        match child.try_wait() {
            Ok(None) => {
                // The child has not been reaped, so its PID cannot have been reused.
                if unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) } == -1 {
                    let err = io::Error::last_os_error();
                    if err.raw_os_error() != Some(libc::ESRCH) {
                        failure = Some(err);
                    }
                }
            }
            Err(e) => failure = Some(e),
            Ok(Some(_)) => {}
        }
    }
    let deadline = Instant::now() + timeout;
    for child in children {
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => thread::sleep(POLL),
                outcome => {
                    if let Err(e) = outcome {
                        failure = Some(e);
                    }
                    if let Err(e) = child.kill() {
                        if e.raw_os_error() != Some(libc::ESRCH) {
                            failure = Some(e);
                        }
                    }
                    if let Err(e) = child.wait() {
                        failure = Some(e);
                    }
                    break;
                }
            }
        }
    }
    failure.map_or(Ok(()), Err)
}

fn supervise(commands: Vec<Command>, timeout: Duration, chart_only: bool) -> io::Result<u8> {
    let mut children = Vec::new();
    let result = (|| {
        for mut command in commands {
            children.push(command.spawn()?);
        }
        while !STOP.load(Ordering::Relaxed) {
            for (index, child) in children.iter_mut().enumerate() {
                if let Some(status) = child.try_wait()? {
                    if chart_only && index == 0 && status.success() {
                        return Ok(0);
                    }
                    return Ok(status.code().filter(|n| *n > 0).unwrap_or(1) as u8);
                }
            }
            thread::sleep(POLL);
        }
        Ok(0)
    })();
    shutdown(&mut children, timeout)?;
    result
}

fn launch(trading: bool, local_port: Option<u16>) -> io::Result<u8> {
    watch_signals()?;
    let directory = tempfile::Builder::new().prefix("nas-market-").tempdir()?;
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))?;
    let mut commands = Vec::new();
    for (name, mode, secure) in [
        ("chart.sock", "market-http", false),
        ("trade.sock", "trade-https", true),
    ] {
        if secure && !trading {
            continue;
        }
        let socket = directory.path().join(name);
        let mut worker = service(secure);
        worker.env("NAS_MARKET_UPSTREAM_SOCKET", &socket);
        if secure {
            worker.env("NAS_MARKET_TRADE_SESSION_DIR", directory.path());
        }
        let mut listener = Command::new(env::current_exe()?);
        listener
            .arg(mode)
            .env("NAS_MARKET_UPSTREAM_SOCKET", &socket);
        if let Some(port) = local_port {
            listener.arg("--local-port").arg(port.to_string());
        }
        commands.push(worker);
        // A relay must share the TLS listener's session store and login lock.
        if secure || !trading || env::var_os("MARKET_RELAY_PEER").is_none() {
            commands.push(listener);
        }
    }
    supervise(commands, Duration::from_secs(25), !trading)
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let mode = args.next();
    let mode = mode.as_deref().and_then(|v| v.to_str());
    if env::var_os("NAS_MARKET_QUOTE_TRIAL").is_some()
        && (env::var("BROKER_PROVIDER").as_deref() != Ok("disabled")
            || env::var_os("OPEND_LOGIN_SOCKET").is_some()
            || env::var_os("NAS_MARKET_SNAPSHOT_DATE").is_some())
    {
        eprintln!("quote trial requires a disabled broker, no OpenD login socket and no snapshot date");
        return ExitCode::from(2);
    }
    if let Some(date) = env::var_os("NAS_MARKET_SNAPSHOT_DATE") {
        let valid = date.to_str().and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
        if valid.is_none()
            || !matches!(mode, Some("chart" | "market-http" | "health-chart"))
            || env::var("BROKER_PROVIDER").as_deref() != Ok("disabled")
            || env::var("OPEND_HOST").as_deref() != Ok("127.0.0.1")
        {
            eprintln!("snapshot requires a valid date, chart only, disabled broker and local OpenD address");
            return ExitCode::from(2);
        }
    }
    // The combined gateway forwards to a fixed market address. Only a
    // standalone chart and its probe can opt into a local development port.
    let local_port = match args.next() {
        None => None,
        Some(flag)
            if flag == "--local-port"
                && matches!(mode, Some("chart" | "market-http" | "health-chart")) =>
        {
            let port = args.next().and_then(|v| v.to_str()?.parse::<u16>().ok());
            if matches!(port, None | Some(0)) || args.next().is_some() {
                return ExitCode::from(2);
            }
            port
        }
        _ => return ExitCode::from(2),
    };
    let result = match mode {
        Some("health-chart") => health::run(false, local_port.unwrap_or(8000)),
        Some("health-combined") => health::run(true, 8000),
        Some("chart") => launch(false, local_port),
        Some("combined") => launch(true, None),
        Some("market-http") => watch_signals().and_then(|_| chart_http::run(false, local_port)),
        Some("trade-https") => watch_signals().and_then(|_| chart_http::run(true, None)),
        _ => {
            eprintln!("usage: nas-market-run chart|health-chart [--local-port PORT] or nas-market-run combined|health-combined");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("nas-market-run: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unresponsive_children_are_killed_and_reaped() {
        // Have the child acknowledge that SIGTERM is ignored before beginning shutdown.
        use std::io::{BufRead, BufReader};
        use std::process::Stdio;
        let mut child = Command::new("sh")
            .args(["-c", "trap '' TERM; echo ready; exec sleep 30"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut ack = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ack)
            .unwrap();
        assert_eq!(ack.trim(), "ready");
        shutdown(std::slice::from_mut(&mut child), Duration::from_millis(100)).unwrap();
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            child.try_wait().unwrap().unwrap().signal(),
            Some(libc::SIGKILL)
        );
    }
}
