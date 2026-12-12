//! Broker-side dispatch for the existing, separate OpenD. Select the native wire codec
//! when the SDK supports it, otherwise call its public method exactly once.
use crate::order_preview::denied;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyInt, PyList},
};

type Obj<'py> = Bound<'py, PyAny>;
fn module(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.import("app.opend_broker")
}
fn env<'py>(py: Python<'py>, key: &str, default: &str) -> PyResult<Obj<'py>> {
    py.import("os")?.call_method1("getenv", (key, default))
}
fn int<'py>(v: &Obj<'py>) -> PyResult<Obj<'py>> {
    v.py().get_type::<PyInt>().call1((v,))
}
fn get<'py>(v: &Obj<'py>, key: &str, default: i64) -> PyResult<Obj<'py>> {
    v.call_method1("get", (key, default))
}
fn supported(ctx: &Obj<'_>, method: &str) -> PyResult<bool> {
    module(ctx.py())?
        .getattr("opend_accounts")?
        .call_method1("supported", (ctx, method))?
        .is_truthy()
}
fn submit<'py>(ctx: &Obj<'py>, name: &str, params: &Bound<'py, PyDict>) -> PyResult<Obj<'py>> {
    ctx.call_method(name, (), Some(params))
}
fn reject(py: Python<'_>, name: &str, detail: &str) -> PyResult<PyErr> {
    Ok(denied(&module(py)?.getattr(name)?, detail))
}
fn unpack<'py>(response: &Obj<'py>, uncertain: bool) -> PyResult<Obj<'py>> {
    let py = response.py();
    let mut it = response.try_iter()?;
    let mut take = |count| {
        it.next().ok_or_else(|| {
            PyValueError::new_err(format!(
                "not enough values to unpack (expected 2, got {count})"
            ))
        })?
    };
    let ret = take(0)?;
    let data = take(1)?;
    if let Some(extra) = it.next() {
        extra?;
        return Err(PyValueError::new_err(
            "too many values to unpack (expected 2)",
        ));
    }
    if ret.ne(0)? {
        let (name, limit) = if uncertain {
            ("BrokerUncertain", 400)
        } else {
            ("BrokerRejected", 600)
        };
        let detail = data
            .str()?
            .to_string()
            .chars()
            .take(limit)
            .collect::<String>();
        return Err(reject(py, name, &detail)?);
    }
    module(py)?.call_method1("records", (data,))
}
fn context_options<'py>(py: Python<'py>, rsa: &Obj<'_>) -> PyResult<Bound<'py, PyDict>> {
    let opts = PyDict::new(py);
    opts.set_item("host", env(py, "OPEND_HOST", "moomoo-opend")?)?;
    opts.set_item("port", int(&env(py, "OPEND_PORT", "11111")?)?)?;
    opts.set_item("is_encrypt", rsa.is_truthy()?)?;
    Ok(opts)
}
#[pyclass(subclass)]
pub struct OpenDBrokerAdapter;

#[pymethods]
impl OpenDBrokerAdapter {
    #[new]
    fn new() -> Self {
        Self
    }
    fn ensure<'py>(slf: &Bound<'py, Self>) -> PyResult<Obj<'py>> {
        let py = slf.py();
        if slf.getattr("ctx")?.is_none() {
            let mm = py.import("moomoo")?;
            let rsa = env(py, "OPEND_RSA_FILE", "")?;
            if rsa.is_truthy()? {
                let config = mm.getattr("SysConfig")?;
                config.call_method1("enable_proto_encrypt", (true,))?;
                config.call_method1("set_init_rsa_file", (&rsa,))?;
            }
            let options = context_options(py, &rsa)?;
            options.set_item("filter_trdmarket", mm.getattr("TrdMarket")?.getattr("US")?)?;
            options.set_item("security_firm", env(py, "TRADING_SECURITY_FIRM", "N/A")?)?;
            let factory = py
                .import("app.opend_connection")?
                .call_method1("packet_context", (mm.getattr("OpenSecTradeContext")?,))?;
            let ctx = factory.call((), Some(&options))?;
            slf.setattr("ctx", ctx)?;
            slf.setattr("generation", slf.getattr("generation")?.add(1)?)?;
        }
        slf.getattr("ctx")
    }
    fn ensure_quote<'py>(slf: &Bound<'py, Self>) -> PyResult<Obj<'py>> {
        let py = slf.py();
        if slf.getattr("quote_ctx")?.is_none() {
            let mm = py.import("moomoo")?;
            let connect = py
                .import("app.opend_connection")?
                .getattr("connect_quote_context")?;
            slf.call_method0("ensure")?;
            let opts = context_options(py, &env(py, "OPEND_RSA_FILE", "")?)?;
            slf.setattr(
                "quote_ctx",
                connect.call((mm.getattr("OpenQuoteContext")?,), Some(&opts))?,
            )?;
        }
        slf.getattr("quote_ctx")
    }
    #[staticmethod]
    fn unpack<'py>(response: &Obj<'py>) -> PyResult<Obj<'py>> {
        unpack(response, false)
    }
    fn accounts<'py>(slf: &Bound<'py, Self>) -> PyResult<Obj<'py>> {
        let ctx = slf.call_method0("ensure")?;
        if supported(&ctx, "get_acc_list")? {
            return module(slf.py())?
                .getattr("opend_accounts")?
                .call_method1("accounts", (ctx,));
        }
        let rows = slf.call_method1("unpack", (ctx.call_method0("get_acc_list")?,))?;
        let out = PyList::empty(slf.py());
        for row in rows.try_iter()? {
            let r = row?;
            if !r
                .call_method1("get", ("trdmarket_auth", ""))?
                .str()?
                .contains("US")?
            {
                continue;
            }
            let env = r.call_method1("get", ("trd_env",))?;
            env.hash()?;
            if (env.eq("REAL")? || env.eq("SIMULATE")?)
                && !r.call_method1("get", ("sim_acc_type",))?.eq("FUTURES")?
            {
                out.append(r)?;
            }
        }
        Ok(out.into_any())
    }
    fn positions<'py>(
        slf: &Bound<'py, Self>,
        acc: &Obj<'py>,
        env: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        portfolio(slf, "position_list_query", "positions", acc, env, None)
    }
    fn funds<'py>(slf: &Bound<'py, Self>, acc: &Obj<'py>, env: &Obj<'py>) -> PyResult<Obj<'py>> {
        portfolio(slf, "accinfo_query", "funds", acc, env, None)
    }
    #[pyo3(signature=(acc,env,refresh=true))]
    fn orders<'py>(
        slf: &Bound<'py, Self>,
        acc: &Obj<'py>,
        env: &Obj<'py>,
        refresh: bool,
    ) -> PyResult<Obj<'py>> {
        portfolio(slf, "order_list_query", "orders", acc, env, Some(refresh))
    }
    fn archive_positions<'py>(slf: &Bound<'py, Self>, account: &Obj<'py>) -> PyResult<Obj<'py>> {
        let rows = slf.call_method1("positions", (account, "REAL"))?;
        let project = module(slf.py())?.getattr("position")?;
        Ok(crate::extra_numeric::map(&rows, |_, r| project.call1((r,)))?.into_any())
    }
    fn archive_fills<'py>(
        slf: &Bound<'py, Self>,
        account: &Obj<'py>,
        start: &Obj<'py>,
        end: &Obj<'py>,
        as_of: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let app = module(py)?;
        let local = as_of.call_method1("astimezone", (app.getattr("ET")?,))?;
        let next = end.add(py.import("datetime")?.call_method1("timedelta", (1,))?)?;
        let until = if end.eq(local.call_method0("date")?)? {
            local
                .call_method1("strftime", ("%Y-%m-%d %H:%M:%S",))?
                .str()?
                .to_string()
        } else {
            format!("{next} 00:00:00")
        };
        let query = PyDict::new(py);
        query.set_item("acc_id", int(account)?)?;
        query.set_item("trd_env", "REAL")?;
        query.set_item("deal_market", "US")?;
        let ctx = slf.call_method0("ensure")?;
        let since = format!("{start} 00:00:00");
        let portfolio = app.getattr("opend_portfolio")?;
        let history = if supported(&ctx, "history_deal_list_query")? {
            portfolio.call_method1("fills", (&ctx, int(account)?, "REAL", (&since, &until)))?
        } else {
            let args = query.copy()?;
            args.set_item("start", since)?;
            args.set_item("end", until)?;
            slf.call_method1("unpack", (submit(&ctx, "history_deal_list_query", &args)?,))?
        };
        let rows = PyList::empty(py);
        let fill = app.getattr("fill")?;
        for row in py
            .import("builtins")?
            .call_method1("reversed", (history,))?
            .try_iter()?
        {
            let row = row?;
            let day = row
                .call_method1("get", ("create_time", ""))?
                .str()?
                .to_string()
                .chars()
                .take(10)
                .collect::<String>();
            if !next.call_method0("isoformat")?.eq(day)? {
                rows.append(fill.call1((row,))?)?;
            }
        }
        if end.eq(local.call_method0("date")?)? {
            let today = if supported(&ctx, "deal_list_query")? {
                portfolio.call_method1("fills", (&ctx, int(account)?, "REAL"))?
            } else {
                query.set_item("refresh_cache", true)?;
                slf.call_method1("unpack", (submit(&ctx, "deal_list_query", &query)?,))?
            };
            for r in today.try_iter()? {
                rows.append(fill.call1((r?,))?)?;
            }
        }
        Ok(rows.into_any())
    }
    #[pyo3(signature=(order,order_id=None))]
    fn capacity<'py>(
        slf: &Bound<'py, Self>,
        order: &Obj<'py>,
        order_id: Option<&Obj<'py>>,
    ) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let ctx = slf.call_method0("ensure")?;
        if supported(&ctx, "acctradinginfo_query")? {
            return module(py)?
                .getattr("opend_portfolio")?
                .call_method1("capacity", (ctx, order, order_id));
        }
        let args = PyDict::new(py);
        for (to, from) in [
            ("order_type", "order_type"),
            ("code", "code"),
            ("price", "reference_price"),
        ] {
            args.set_item(to, order.get_item(from)?)?;
        }
        args.set_item("acc_id", int(&order.get_item("acc_id")?)?)?;
        args.set_item("trd_env", order.get_item("env")?)?;
        args.set_item("session", order.get_item("session")?)?;
        args.set_item("order_id", order_id)?;
        let rows = slf.call_method1("unpack", (submit(&ctx, "acctradinginfo_query", &args)?,))?;
        if !rows.is_truthy()? {
            return Err(reject(py, "TradeError", "券商没有返回可交易数量")?);
        }
        rows.get_item(0)
    }

    #[pyo3(signature=(password=None,lock=false))]
    fn unlock(slf: &Bound<'_, Self>, password: Option<&Obj<'_>>, lock: bool) -> PyResult<()> {
        let py = slf.py();
        let ctx = slf.call_method0("ensure")?;
        let accepted = if supported(&ctx, "unlock_trade")? {
            module(py)?
                .getattr("opend_commands")?
                .call_method1("set_lock", (&ctx, password, !lock))?
                .is_truthy()?
        } else {
            let args = PyDict::new(py);
            args.set_item("password", password)?;
            args.set_item("is_unlock", !lock)?;
            submit(&ctx, "unlock_trade", &args)?.get_item(0)?.eq(0)?
        };
        if !accepted {
            return Err(reject(
                py,
                "TradeError",
                "交易解锁/锁定失败，请检查密码、账号状态及券商令牌限制",
            )?);
        }
        Ok(())
    }
    fn option_chain<'py>(
        slf: &Bound<'py, Self>,
        symbol: &Obj<'py>,
        expiry: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let app = module(py)?;
        if !app
            .getattr("STOCK_SYMBOL")?
            .call_method1("fullmatch", (symbol,))?
            .is_truthy()?
            || app
                .getattr("OPTION_SYMBOL")?
                .call_method1("fullmatch", (symbol,))?
                .is_truthy()?
        {
            return Err(reject(py, "TradeError", "请输入美股正股或 ETF 代码")?);
        }
        let ctx = slf.call_method0("ensure_quote")?;
        if expiry.is_truthy()? {
            if let Err(e) = app
                .getattr("datetime")?
                .call_method1("strptime", (expiry, "%Y-%m-%d"))
            {
                return Err(if e.is_instance_of::<PyValueError>(py) {
                    reject(py, "TradeError", "到期日格式应为 YYYY-MM-DD")?
                } else {
                    e
                });
            }
        }
        app.call_method1(
            "opend_option_book",
            (
                slf,
                ctx,
                symbol,
                expiry,
                app.getattr("opend_options")?.getattr("fetch")?,
                app.getattr("time")?.getattr("time")?,
            ),
        )
    }
    fn quote<'py>(slf: &Bound<'py, Self>, symbol: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let app = module(py)?;
        if !app
            .getattr("SYMBOL")?
            .call_method1("fullmatch", (symbol,))?
            .is_truthy()?
        {
            return Err(reject(
                py,
                "TradeError",
                "请输入美股股票、ETF 或期权合约代码",
            )?);
        }
        app.call_method1(
            "opend_ticket_quote",
            (
                slf,
                symbol,
                app.getattr("opend_trade_quote")?,
                app.getattr("STOCK_SYMBOL")?,
                app.getattr("TradeError")?,
            ),
        )
    }
    fn place<'py>(
        slf: &Bound<'py, Self>,
        order: &Obj<'py>,
        remark: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let args = PyDict::new(py);
        args.set_item("price", get(order, "price", 0)?)?;
        for (key, source) in [
            ("qty", "qty"),
            ("code", "code"),
            ("trd_side", "side"),
            ("order_type", "order_type"),
            ("trd_env", "env"),
        ] {
            args.set_item(key, order.get_item(source)?)?;
        }
        args.set_item("acc_id", int(&order.get_item("acc_id")?)?)?;
        for key in ["time_in_force", "session"] {
            args.set_item(key, order.get_item(key)?)?;
        }
        args.set_item("remark", remark)?;
        trailing(&args, order)?;
        let ctx = slf.call_method0("ensure")?;
        if supported(&ctx, "place_order")? {
            return module(py)?
                .getattr("opend_commands")?
                .call_method1("place", (ctx, args));
        }
        // A nonzero SDK status after an order write is ambiguous. It must never imply a safe retry.
        unpack(&submit(&ctx, "place_order", &args)?, true)
    }
    #[pyo3(signature=(order,cancel=false))]
    fn modify<'py>(slf: &Bound<'py, Self>, order: &Obj<'py>, cancel: bool) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let args = PyDict::new(py);
        args.set_item("modify_order_op", if cancel { "CANCEL" } else { "NORMAL" })?;
        args.set_item("order_id", order.get_item("order_id")?)?;
        for key in ["qty", "price"] {
            args.set_item(key, get(order, key, 0)?)?;
        }
        args.set_item("acc_id", int(&order.get_item("acc_id")?)?)?;
        args.set_item("trd_env", order.get_item("env")?)?;
        if !cancel {
            trailing(&args, order)?;
        }
        let ctx = slf.call_method0("ensure")?;
        if supported(&ctx, "modify_order")? {
            return module(py)?
                .getattr("opend_commands")?
                .call_method1("modify", (ctx, args, cancel));
        }
        unpack(&submit(&ctx, "modify_order", &args)?, true)
    }
    fn close(slf: &Bound<'_, Self>) -> PyResult<()> {
        for ctx in [slf.getattr("ctx")?, slf.getattr("quote_ctx")?] {
            if !ctx.is_none() {
                ctx.call_method0("close")?;
            }
        }
        slf.setattr("ctx", slf.py().None())?;
        slf.setattr("quote_ctx", slf.py().None())
    }
}

fn trailing(args: &Bound<'_, PyDict>, order: &Obj<'_>) -> PyResult<()> {
    for key in ["aux_price", "trail_type", "trail_value", "trail_spread"] {
        if order.contains(key)? {
            args.set_item(key, order.get_item(key)?)?;
        }
    }
    Ok(())
}
fn portfolio<'py>(
    slf: &Bound<'py, OpenDBrokerAdapter>,
    method: &str,
    operation: &str,
    acc: &Obj<'py>,
    env: &Obj<'py>,
    refresh: Option<bool>,
) -> PyResult<Obj<'py>> {
    let py = slf.py();
    let ctx = slf.call_method0("ensure")?;
    if supported(&ctx, method)? {
        let codec = module(py)?.getattr("opend_portfolio")?;
        return if let Some(flag) = refresh {
            codec.call_method1(operation, (ctx, int(acc)?, env, flag))
        } else {
            codec.call_method1(operation, (ctx, int(acc)?, env))
        };
    }
    let args = PyDict::new(py);
    if operation == "positions" {
        args.set_item("position_market", "US")?;
    } else if operation == "orders" {
        args.set_item("order_market", "US")?;
    }
    args.set_item("acc_id", int(acc)?)?;
    args.set_item("trd_env", env)?;
    if operation == "funds" {
        args.set_item("currency", "USD")?;
    } else {
        args.set_item("refresh_cache", refresh.unwrap_or(true))?;
    }
    slf.call_method1("unpack", (submit(&ctx, method, &args)?,))
}
