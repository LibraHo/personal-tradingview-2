//! Single-threaded broker access for the TLS engine. Adapter callbacks may
//! re-enter its read APIs, so never retain an exclusive borrow across a callback.
use crate::order_preview::{denied, get};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyString, PyTuple},
};
use std::collections::VecDeque;

#[derive(Default)]
#[pyclass(subclass,extends=crate::trade_journal::TradeJournal)]
pub struct BrokerAccess {
    unlock_attempts: VecDeque<f64>,
    submissions: VecDeque<f64>,
}

fn now(py: Python<'_>, clock: &str) -> PyResult<f64> {
    py.import("time")?.call_method0(clock)?.extract()
}
fn reject<T>(py: Python<'_>, msg: &str) -> PyResult<T> {
    Err(denied(
        &py.import("app.trading")?.getattr("TradeError")?,
        msg,
    ))
}
fn environment(env: &Bound<'_, PyAny>) -> PyResult<bool> {
    env.hash()?;
    Ok(env.eq("REAL")? || env.eq("SIMULATE")?)
}
fn public_fields<'py>(record: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
    let visible = PyDict::new(record.py());
    for item in record.call_method0("items")?.try_iter()? {
        let item = item?;
        let name = item.get_item(0)?;
        if !name.eq("owner")? {
            visible.set_item(name, item.get_item(1)?)?;
        }
    }
    Ok(visible)
}

#[pymethods]
impl BrokerAccess {
    #[new]
    #[pyo3(signature=(*_args,**_kwargs))]
    fn new(
        _args: &Bound<'_, PyTuple>,
        _kwargs: Option<&Bound<'_, PyDict>>,
    ) -> (Self, crate::trade_journal::TradeJournal) {
        (Self::default(), crate::trade_journal::TradeJournal)
    }

    fn initialize_broker(slf: &Bound<'_, Self>) -> PyResult<()> {
        let py = slf.py();
        let env = py.import("os")?;
        let convert = py.import("builtins")?;
        slf.setattr("grant", py.None())?;
        slf.setattr(
            "max_notional",
            convert.call_method1(
                "float",
                (env.call_method1("getenv", ("TRADING_MAX_ORDER_USD", "10000"))?,),
            )?,
        )?;
        slf.setattr(
            "max_shares",
            convert.call_method1(
                "int",
                (env.call_method1("getenv", ("TRADING_MAX_SHARES", "1000"))?,),
            )?,
        )?;
        slf.setattr("last_activity", now(py, "time")?)?;
        slf.setattr("account_cache", (0, PyList::empty(py)))?;
        for name in ["previews", "quote_cache", "option_chain_cache"] {
            slf.setattr(name, PyDict::new(py))?;
        }
        slf.call_method0("_initialize_log")?;
        slf.call_method0("init_protection")?;
        Ok(())
    }

    fn normalize<'py>(
        slf: &Bound<'py, Self>,
        data: &Bound<'py, PyDict>,
    ) -> PyResult<Bound<'py, PyDict>> {
        crate::order_normalize::trade_normalize(slf.py(), slf.as_any(), data)
    }

    #[pyo3(signature=(order,existing=None))]
    fn check_capacity<'py>(
        slf: &Bound<'py, Self>,
        order: &Bound<'py, PyDict>,
        existing: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<()> {
        let api = slf.py().import("app.trading")?;
        crate::order_preview::trade_capacity(
            &slf.getattr("broker")?,
            order,
            existing,
            &api.getattr("number")?,
            &api.getattr("ACTIVE")?,
            &api.getattr("TradeError")?,
        )
    }

    fn preview<'py>(
        slf: &Bound<'py, Self>,
        owner: &Bound<'py, PyAny>,
        data: &Bound<'py, PyDict>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = slf.py();
        crate::order_preview::trade_preview(
            py,
            slf.as_any(),
            owner,
            data,
            &py.import("secrets")?.getattr("token_urlsafe")?,
            &py.import("time")?.getattr("time")?,
            &py.import("app.trading")?.getattr("TradeError")?,
        )
    }

    #[pyo3(signature=(owner,preview_id,op_id,strategy_arm=None))]
    fn commit<'py>(
        slf: &Bound<'py, Self>,
        owner: &Bound<'py, PyAny>,
        preview_id: &Bound<'py, PyAny>,
        op_id: &Bound<'py, PyAny>,
        strategy_arm: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = slf.py();
        let api = py.import("app.trading")?;
        let empty = py.None();
        crate::order_commit::trade_commit(
            py,
            slf.as_any(),
            owner,
            preview_id,
            op_id,
            strategy_arm.unwrap_or(empty.bind(py)),
            &py.import("time")?.getattr("time")?,
            &api.getattr("TradeError")?,
            api.getattr("BrokerRejected")?.downcast()?,
            api.getattr("BrokerUncertain")?.downcast()?,
        )
    }

    fn reconcile<'py>(
        slf: &Bound<'py, Self>,
        op_id: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = slf.py();
        crate::order_commit::trade_reconcile(
            py,
            slf.as_any(),
            op_id,
            &py.import("app.trading")?.getattr("TradeError")?,
        )
    }

    fn strategy_execute<'py>(
        slf: &Bound<'py, Self>,
        owner: &Bound<'py, PyAny>,
        config: &Bound<'py, PyAny>,
        side: &Bound<'py, PyAny>,
        signal: &Bound<'py, PyAny>,
        arm: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        crate::strategy_order::execute_strategy(slf.as_any(), owner, config, side, signal, arm)
    }

    #[pyo3(signature=(value=None))]
    fn preferences<'py>(
        slf: &Bound<'py, Self>,
        value: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        crate::trading_presets::trade_presets(slf.as_any(), value)
    }

    fn nearest_option<'py>(
        slf: &Bound<'py, Self>,
        code: &Bound<'py, PyAny>,
        expiry: &Bound<'py, PyAny>,
        direction: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        crate::broker_options::nearest_option(slf.py(), slf.as_any(), code, expiry, direction)
    }

    fn option_size<'py>(
        slf: &Bound<'py, Self>,
        acc: &Bound<'py, PyAny>,
        env: &Bound<'py, PyAny>,
        code: &Bound<'py, PyAny>,
        side: &Bound<'py, PyAny>,
        fraction: &Bound<'py, PyAny>,
        limit: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        crate::broker_options::option_size(
            slf.py(),
            slf.as_any(),
            acc,
            env,
            code,
            side,
            fraction,
            limit,
        )
    }

    fn accounts<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyAny>> {
        let py = slf.py();
        slf.setattr("last_activity", now(py, "time")?)?;
        let cache = slf.getattr("account_cache")?;
        if now(py, "time")? - cache.get_item(0)?.extract::<f64>()? > 15. {
            let rows = slf.getattr("broker")?.call_method0("accounts")?;
            for row in rows.try_iter()? {
                let row = row?;
                let id = get(&row, "acc_id")?;
                if !id.is_instance_of::<PyString>()
                    || !id.call_method0("strip")?.is_truthy()?
                    || !environment(&get(&row, "trd_env")?)?
                {
                    return reject(py, "券商账户缺少精确的账户编号或交易环境");
                }
            }
            slf.setattr("account_cache", (now(py, "time")?, &rows))?;
            Ok(rows)
        } else {
            cache.get_item(1)
        }
    }

    fn account<'py>(
        slf: &Bound<'py, Self>,
        acc: &Bound<'py, PyAny>,
        env: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if !environment(env)? {
            return reject(slf.py(), "请选择有效的交易环境");
        }
        for row in slf.call_method0("accounts")?.try_iter()? {
            let row = row?;
            if row.get_item("acc_id")?.str()?.as_any().eq(acc.str()?)?
                && row.get_item("trd_env")?.eq(env)?
            {
                return Ok(row);
            }
        }
        reject(slf.py(), "账号与交易环境不匹配，或账号没有美股权限")
    }

    fn unlock<'py>(
        slf: &Bound<'py, Self>,
        owner: &Bound<'py, PyAny>,
        acc: &Bound<'py, PyAny>,
        password: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = slf.py();
        slf.call_method1("account", (acc, "REAL"))?;
        let stamp = now(py, "time")?;
        {
            let mut access = slf.borrow_mut();
            let attempts = &mut access.unlock_attempts;
            while attempts.front().is_some_and(|t| stamp - t > 60.) {
                attempts.pop_front();
            }
            if attempts.len() >= 3 {
                return reject(py, "解锁尝试过多，请一分钟后再试");
            }
            attempts.push_back(stamp);
        }
        let broker = slf.getattr("broker")?;
        broker.call_method1("unlock", (password,))?;
        let grant = PyDict::new(py);
        grant.set_item("owner", owner)?;
        grant.set_item("acc_id", acc.str()?)?;
        let expires = now(py, "time")? + 900.;
        grant.set_item("expires", expires)?;
        grant.set_item("generation", broker.getattr("generation")?)?;
        slf.setattr("grant", grant)?;
        let result = PyDict::new(py);
        result.set_item("expires", expires)?;
        Ok(result)
    }

    fn lock<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyDict>> {
        let py = slf.py();
        slf.call_method1(
            "pause_protections",
            ("交易已锁定，后续成交不会自动挂止损；请核对未成交买单并手动处理或解锁后恢复",),
        )?;
        let had_grant = !slf.getattr("grant")?.is_none();
        slf.setattr("grant", py.None())?;
        slf.getattr("previews")?.call_method0("clear")?;
        if had_grant {
            let kwargs = PyDict::new(py);
            kwargs.set_item("lock", true)?;
            slf.getattr("broker")?
                .call_method("unlock", (), Some(&kwargs))?;
        }
        let result = PyDict::new(py);
        result.set_item("locked", true)?;
        Ok(result)
    }

    fn authorize(
        slf: &Bound<'_, Self>,
        owner: &Bound<'_, PyAny>,
        acc: &Bound<'_, PyAny>,
        env: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        slf.call_method1("account", (acc, env))?;
        if env.eq("REAL")? {
            let grant = slf.getattr("grant")?;
            if !grant.is_truthy()?
                || !grant.get_item("owner")?.eq(owner)?
                || !grant.get_item("acc_id")?.eq(acc.str()?)?
                || grant.get_item("expires")?.le(now(slf.py(), "time")?)?
                || !grant
                    .get_item("generation")?
                    .eq(slf.getattr("broker")?.getattr("generation")?)?
            {
                return reject(slf.py(), "实盘已锁定，请先在本页面解锁此账号");
            }
        }
        Ok(())
    }

    fn strategy_authorize<'py>(
        slf: &Bound<'py, Self>,
        owner: &Bound<'py, PyAny>,
        acc: &Bound<'py, PyAny>,
        env: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        slf.call_method1("authorize", (owner, acc, env))?;
        let result = PyDict::new(slf.py());
        if env.eq("REAL")? {
            result.set_item("expires", slf.getattr("grant")?.get_item("expires")?)?;
        } else {
            result.set_item("expires", now(slf.py(), "time")? + 600.)?;
        }
        Ok(result)
    }

    fn find_order<'py>(
        slf: &Bound<'py, Self>,
        acc: &Bound<'py, PyAny>,
        env: &Bound<'py, PyAny>,
        order_id: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let trading = slf.py().import("app.trading")?;
        for row in slf
            .getattr("broker")?
            .call_method1("orders", (acc, env))?
            .try_iter()?
        {
            let row = row?;
            if row
                .get_item("order_id")?
                .str()?
                .as_any()
                .eq(order_id.str()?)?
            {
                if !row.is_truthy()?
                    || !trading
                        .getattr("SYMBOL")?
                        .call_method1(
                            "fullmatch",
                            (row.call_method1("get", ("code", ""))?.str()?,),
                        )?
                        .is_truthy()?
                {
                    break;
                }
                if !trading
                    .getattr("ACTIVE")?
                    .contains(get(&row, "order_status")?)?
                {
                    return reject(slf.py(), "订单已结束或状态不允许操作");
                }
                return Ok(row);
            }
        }
        reject(slf.py(), "找不到该账号的美股订单")
    }

    fn acknowledge_unknown<'py>(
        slf: &Bound<'py, Self>,
        op_id: &Bound<'py, PyAny>,
        confirmation: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let op = slf.call_method1("operation", (op_id,))?;
        if !op.is_truthy()?
            || op.get_item("state")?.ne("UNKNOWN")?
            || now(slf.py(), "time")?
                .into_pyobject(slf.py())?
                .sub(op.get_item("created")?)?
                .lt(60)?
        {
            return reject(slf.py(), "请至少等待一分钟并先核对券商订单");
        }
        let id = op_id.str()?;
        if !confirmation.eq(format!("已在券商核对 {id}"))?
            && !(slf.getattr("config")?.getattr("source_id")?.eq("opend")?
                && confirmation.eq(format!("已在moomoo核对 {id}"))?)
        {
            return reject(slf.py(), "请完整输入核对确认文字");
        }
        slf.call_method1("_settle_operation", (op_id, "MANUALLY_REVIEWED"))?;
        slf.call_method1("operation", (op_id,))
    }

    fn tick(slf: &Bound<'_, Self>) -> PyResult<()> {
        let py = slf.py();
        let grant = slf.getattr("grant")?;
        if grant.is_truthy()? && grant.get_item("expires")?.le(now(py, "time")?)? {
            slf.call_method0("lock")?;
        }
        let previews = PyDict::new(py);
        for item in slf.getattr("previews")?.call_method0("items")?.try_iter()? {
            let item = item?;
            let preview = item.get_item(1)?;
            if preview.get_item("expires")?.gt(now(py, "time")?)? {
                previews.set_item(item.get_item(0)?, preview)?;
            }
        }
        slf.setattr("previews", previews)?;
        slf.call_method0("protection_tick")?;
        if !slf.getattr("grant")?.is_truthy()?
            && now(py, "time")? - slf.getattr("last_activity")?.extract::<f64>()? > 120.
        {
            slf.getattr("broker")?.call_method0("close")?;
            slf.setattr("account_cache", (0, PyList::empty(py)))?;
        }
        Ok(())
    }

    fn state<'py>(
        slf: &Bound<'py, Self>,
        owner: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = slf.py();
        slf.setattr("last_activity", now(py, "time")?)?;
        let grant = slf.getattr("grant")?;
        let config = slf.getattr("config")?;
        let result = PyDict::new(py);
        result.set_item("broker_provider", config.getattr("source_id")?)?;
        result.set_item(
            "real_enabled",
            config.getattr("capabilities")?.contains("trading")?,
        )?;
        let visible = if grant.is_truthy()? && grant.get_item("owner")?.eq(owner)? {
            Some(public_fields(&grant)?)
        } else {
            None
        };
        result.set_item("unlock", visible)?;
        result.set_item("max_notional", slf.getattr("max_notional")?)?;
        result.set_item("max_shares", slf.getattr("max_shares")?)?;
        result.set_item("server_time", now(py, "time")?)?;
        Ok(result)
    }

    fn snapshot<'py>(
        slf: &Bound<'py, Self>,
        acc: &Bound<'py, PyAny>,
        env: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = slf.py();
        slf.call_method1("account", (acc, env))?;
        let out = PyDict::new(py);
        for name in ["positions", "orders", "funds"] {
            out.set_item(name, slf.getattr("broker")?.call_method1(name, (acc, env))?)?;
        }
        out.set_item("as_of", now(py, "time")?)?;
        let plans = PyList::empty(py);
        for plan in slf.call_method1("protections", (acc, env))?.try_iter()? {
            plans.append(public_fields(&plan?)?)?;
        }
        out.set_item("protections", plans)?;
        Ok(out)
    }

    fn quote<'py>(slf: &Bound<'py, Self>, code: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let py = slf.py();
        slf.setattr("last_activity", now(py, "time")?)?;
        let cache = slf.getattr("quote_cache")?;
        let entry = cache.call_method1("get", (code, (0, py.None())))?;
        if now(py, "time")? - entry.get_item(0)?.extract::<f64>()? > 3. {
            let result = slf.getattr("broker")?.call_method1("quote", (code,))?;
            cache.set_item(code, (now(py, "time")?, &result))?;
            return Ok(result);
        }
        entry.get_item(1)
    }

    #[pyo3(signature=(code,expiry=""))]
    fn option_chain<'py>(
        slf: &Bound<'py, Self>,
        code: &Bound<'py, PyAny>,
        expiry: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = slf.py();
        slf.setattr("last_activity", now(py, "time")?)?;
        let key = (code, expiry);
        let cache = slf.getattr("option_chain_cache")?;
        let entry = cache.call_method1("get", (key, (0, py.None())))?;
        if now(py, "time")? - entry.get_item(0)?.extract::<f64>()? > 300. {
            let result = slf.getattr("broker")?.call_method1("option_chain", key)?;
            if cache.len()? >= 32 {
                cache.call_method0("clear")?;
            }
            cache.set_item(key, (now(py, "time")?, &result))?;
            return Ok(result);
        }
        entry.get_item(1)
    }

    fn rate(slf: &Bound<'_, Self>) -> PyResult<()> {
        let py = slf.py();
        let stamp = now(py, "monotonic")?;
        let delay = {
            let mut access = slf.borrow_mut();
            let sent = &mut access.submissions;
            while sent.front().is_some_and(|t| stamp - t >= 30.) {
                sent.pop_front();
            }
            if sent.len() >= 12 {
                return reject(py, "操作过于频繁，请稍后再试；已为券商限频预留余量");
            }
            sent.back().is_some_and(|t| stamp - t < 0.05)
        };
        if delay {
            py.import("time")?.call_method1("sleep", (0.05,))?;
        }
        let sent_at = now(py, "monotonic")?;
        slf.borrow_mut().submissions.push_back(sent_at);
        Ok(())
    }
}
