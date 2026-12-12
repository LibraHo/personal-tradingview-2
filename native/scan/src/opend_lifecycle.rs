//! Quote and trade contexts share one connection lifecycle. SDK hooks supply the
//! timer, connect waiter and subscription callbacks used by existing callers.
use pyo3::{prelude::*, types::PyDict};
type Obj<'py> = Bound<'py, PyAny>;

fn locked<T>(ctx: &Obj<'_>, f: impl FnOnce() -> PyResult<T>) -> PyResult<T> {
    let lock = ctx.getattr("_lock")?;
    lock.call_method0("acquire")?;
    let result = f();
    lock.call_method0("release")?;
    result
}

fn status(ctx: &Obj<'_>) -> PyResult<String> {
    ctx.getattr("_status")?.extract()
}

fn clear(ctx: &Obj<'_>, sdk: &Obj<'_>) -> PyResult<()> {
    sdk.getattr("FutuConnMng")?
        .call_method1("remove_conn", (ctx.getattr("_opend_conn_id")?,))?;
    ctx.setattr("_opend_conn_id", 0)?;
    let timer = ctx.getattr("_reconnect_timer")?;
    if !timer.is_none() {
        timer.call_method0("cancel")?;
        ctx.setattr("_reconnect_timer", ctx.py().None())?;
    }
    Ok(())
}

fn close_executor(ctx: &Obj<'_>) -> PyResult<()> {
    let executor = ctx.getattr("_callback_executor")?;
    if ctx.getattr("_auto_reconnect")?.is_truthy()? {
        ctx.setattr(
            "_callback_executor",
            ctx.call_method0("_new_callback_executor")?,
        )?;
    }
    if executor.is_truthy()? {
        executor.call_method0("close")?;
    }
    Ok(())
}

fn release_session(ctx: &Obj<'_>, sdk: &Obj<'_>) -> PyResult<()> {
    close_executor(ctx)?;
    ctx.call_method1(
        "_pop_all_req_info",
        (sdk.getattr("PacketErr")?.getattr("Disconnect")?,),
    )?;
    clear(ctx, sdk)
}

fn close_socket(ctx: &Obj<'_>, reason: &Obj<'_>) -> PyResult<()> {
    let kwargs = PyDict::new(ctx.py());
    kwargs.set_item("reason", reason)?;
    ctx.getattr("_net_mgr")?
        .call_method("close", (ctx.getattr("_conn_id")?,), Some(&kwargs))?;
    Ok(())
}

#[pyclass]
pub struct OpenDLifecycle;

#[pymethods]
impl OpenDLifecycle {
    #[staticmethod]
    fn connect(ctx: &Obj<'_>, sdk: &Obj<'_>) -> PyResult<i32> {
        let pending = locked(ctx, || {
            match status(ctx)?.as_str() {
                "CONNECTED" | "READY" => return Ok(Err(0)),
                "START" => ctx.setattr("_status", "CONNECTING")?,
                _ => return Ok(Err(-1)),
            }
            let addr = (
                ctx.getattr("_OpenContextBase__host")?,
                ctx.getattr("_OpenContextBase__port")?,
            );
            let kwargs = PyDict::new(ctx.py());
            kwargs.set_item("is_sync", true)?;
            let reply = ctx.getattr("_net_mgr")?.call_method(
                "connect",
                (addr, ctx, 20, ctx.call_method0("is_encrypt")?),
                Some(&kwargs),
            )?;
            let waiter = reply.get_item(1)?;
            if reply.get_item(0)?.eq(0)? {
                ctx.setattr("_conn_id", waiter.getattr("conn_id")?)?;
            }
            Ok(Ok(waiter))
        })?;
        let waiter = match pending {
            Ok(waiter) => waiter,
            Err(code) => return Ok(code),
        };
        waiter.call_method0("wait")?;
        if waiter
            .getattr("err")?
            .is(&sdk.getattr("ConnectErr")?.getattr("Ok")?)
        {
            Ok(0)
        } else {
            let mut msg = waiter.getattr("msg")?.str()?.to_string();
            if msg.is_empty() {
                msg = waiter.getattr("err")?.str()?.to_string();
            }
            sdk.getattr("logger")?.call_method1(
                "warning2",
                (
                    sdk.getattr("FTLog")?.getattr("BOTH_FILE_CONSOLE")?,
                    format!(
                        "Connect fail: conn={}; msg={msg}; context={ctx}",
                        ctx.call_method0("conn_str")?
                    ),
                ),
            )?;
            Ok(-1)
        }
    }

    #[staticmethod]
    fn initialize(ctx: &Obj<'_>, sdk: &Obj<'_>) -> PyResult<i32> {
        match locked(ctx, || status(ctx))?.as_str() {
            "READY" => return Ok(0),
            "START" => (),
            _ => return Ok(-1),
        }
        let ret = ctx.call_method0("_connect_sync")?.extract()?;
        if ret != 0 {
            return Ok(ret);
        }
        let result = ctx.call_method0("_send_init_connect_sync")?;
        let ret = result.get_item(0)?.extract()?;
        let logger = sdk.getattr("logger")?;
        let target = sdk.getattr("FTLog")?.getattr("BOTH_FILE_CONSOLE")?;
        let conn = ctx.call_method0("conn_str")?;
        if ret != 0 {
            logger.call_method1(
                "warning2",
                (
                    target,
                    format!(
                        "init connect fail: conn={conn} msg={} context={ctx}",
                        result.get_item(1)?
                    ),
                ),
            )?;
            return Ok(ret);
        }
        logger.call_method1(
            "info2",
            (
                target,
                format!("New connect ready: conn={conn} context={ctx}"),
            ),
        )?;
        let hook = ctx.call_method0("on_api_socket_reconnected")?;
        if !hook.get_item(0)?.eq(0)? {
            logger.call_method1(
                "warning",
                (format!(
                    "on_api_socket_reconnected fail: msg={}",
                    hook.get_item(1)?
                ),),
            )?;
        }
        Ok(0)
    }

    #[staticmethod]
    fn connected(ctx: &Obj<'_>, sdk: &Obj<'_>, info: &Obj<'_>) -> PyResult<()> {
        locked(ctx, || {
            let errors = sdk.getattr("ConnectErr")?;
            let ok = info.getattr("err")?.eq(errors.getattr("Ok")?)?;
            match status(ctx)?.as_str() {
                "CONNECTING" => ctx.setattr("_status", if ok { "CONNECTED" } else { "CLOSED" })?,
                "CLOSING" => {
                    ctx.setattr("_status", "CLOSED")?;
                    if ok {
                        info.setattr("err", errors.getattr("CallClose")?)?;
                    }
                }
                _ => (),
            }
            Ok(())
        })?;
        if info.getattr("is_sync")?.is_truthy()? {
            info.call_method0("notify_finish")?;
        }
        Ok(())
    }

    #[staticmethod]
    fn close(ctx: &Obj<'_>, sdk: &Obj<'_>, reason: &Obj<'_>) -> PyResult<()> {
        locked(ctx, || {
            if reason.is(&sdk.getattr("CloseReason")?.getattr("Close")?) {
                ctx.setattr("_auto_reconnect", false)?;
            }
            let state = status(ctx)?;
            if matches!(state.as_str(), "CLOSING" | "CLOSED") {
                return Ok(());
            }
            clear(ctx, sdk)?;
            match state.as_str() {
                "START" | "WAIT_RECONNECT" => {
                    close_executor(ctx)?;
                    ctx.setattr("_status", "CLOSED")?;
                }
                "CONNECTED" | "READY" | "CONNECTING" => {
                    ctx.setattr("_status", "CLOSING")?;
                    close_socket(ctx, reason)?;
                }
                _ => (),
            }
            Ok(())
        })
    }

    #[staticmethod]
    fn disconnected(ctx: &Obj<'_>, sdk: &Obj<'_>, reason: &Obj<'_>, msg: &Obj<'_>) -> PyResult<()> {
        let logger = sdk.getattr("logger")?;
        let conn = ctx.call_method0("conn_str")?;
        let message = if reason.is(&sdk.getattr("CloseReason")?.getattr("Close")?) {
            let s = format!("Disconnected: conn={conn} reason=CallClose");
            logger.call_method1("info", (&s,))?;
            s
        } else {
            logger.call_method1(
                "warning",
                (format!(
                    "Disconnected: conn={conn} reason={reason} msg={msg}"
                ),),
            )?;
            format!(
                "Disconnected: conn={conn} reason={} msg={msg}",
                reason.getattr("name")?
            )
        };
        logger.call_method1(
            "info2",
            (sdk.getattr("FTLog")?.getattr("ONLY_CONSOLE")?, message),
        )?;
        locked(ctx, || {
            ctx.setattr("_status", "CLOSED")?;
            release_session(ctx, sdk)?;
            if ctx.getattr("_auto_reconnect")?.is_truthy()? {
                ctx.call_method0("_wait_reconnect")?;
            }
            Ok(())
        })
    }

    #[staticmethod]
    fn schedule(ctx: &Obj<'_>, sdk: &Obj<'_>, delay: &Obj<'_>) -> PyResult<()> {
        locked(ctx, || {
            if !ctx.getattr("_auto_reconnect")?.is_truthy()?
                || matches!(
                    status(ctx)?.as_str(),
                    "CONNECTED" | "CONNECTING" | "CLOSING"
                )
                || !ctx.getattr("_reconnect_timer")?.is_none()
            {
                return Ok(());
            }
            ctx.setattr("_status", "WAIT_RECONNECT")?;
            ctx.setattr("_opend_conn_id", 0)?;
            ctx.setattr("_conn_id", 0)?;
            let timer = sdk.call_method1("Timer", (delay, ctx.getattr("_reconnect")?))?;
            ctx.setattr("_reconnect_timer", &timer)?;
            timer.call_method0("start")?;
            Ok(())
        })
    }

    #[staticmethod]
    fn reconnect(ctx: &Obj<'_>, sdk: &Obj<'_>) -> PyResult<()> {
        let start = locked(ctx, || {
            let timer = ctx.getattr("_reconnect_timer")?;
            if timer.is_none() {
                return Ok(false);
            } // Cancelled during close.
            timer.call_method0("cancel")?;
            ctx.setattr("_reconnect_timer", ctx.py().None())?;
            let start = ctx.getattr("_auto_reconnect")?.is_truthy()?;
            if start {
                ctx.setattr("_status", "START")?;
            }
            Ok(start)
        })?;
        if !start {
            return Ok(());
        }
        let connected = match ctx.call_method0("_init_connect_sync") {
            Ok(ret) => ret.eq(0)?,
            Err(err) if err.is_instance_of::<pyo3::exceptions::PyException>(ctx.py()) => false,
            Err(err) => return Err(err),
        };
        if !connected {
            locked(ctx, || {
                close_socket(ctx, &sdk.getattr("CloseReason")?.getattr("CloseNoNotify")?)?;
                release_session(ctx, sdk)?;
                if ctx.getattr("_auto_reconnect")?.is_truthy()? {
                    ctx.call_method1("_wait_reconnect", (ctx.getattr("_reconnect_interval")?,))?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
