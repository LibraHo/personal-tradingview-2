//! Recheck the preview, reserve its operation durably, then dispatch once.
//! Adapter failures after reservation never trigger another dispatch.
use crate::order_preview::{denied, get};
use pyo3::{
    exceptions::PyException,
    prelude::*,
    types::{PyDict, PyList, PyType},
};

#[pyclass(frozen)]
struct AccountFence {
    account: Py<PyAny>,
    env: Py<PyAny>,
    error: Py<PyAny>,
}

#[pymethods]
impl AccountFence {
    fn __call__(&self, py: Python<'_>, payloads: &Bound<'_, PyAny>) -> PyResult<()> {
        let decode = py.import("json")?.getattr("loads")?;
        let mut blocked = false;
        for raw in payloads.try_iter()? {
            let payload = decode.call1((raw?,))?;
            if payload.get_item("acc_id")?.eq(self.account.bind(py))?
                && payload.get_item("env")?.eq(self.env.bind(py))?
            {
                blocked = true;
            }
        }
        if blocked {
            return Err(denied(
                self.error.bind(py),
                "此账号有结果待核对的操作，请先核对流水，避免重复下单",
            ));
        }
        Ok(())
    }
}

fn check_arm(
    arm: &Bound<'_, PyAny>,
    clock: &Bound<'_, PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if !arm.is_none()
        && (get(arm, "cancelled")?.is_truthy()? || arm.get_item("expires")?.le(clock.call0()?)?)
    {
        return Err(denied(error, "策略授权已取消或到期，未提交"));
    }
    Ok(())
}

#[pyfunction]
pub fn trade_commit<'py>(
    py: Python<'py>,
    engine: &Bound<'py, PyAny>,
    owner: &Bound<'py, PyAny>,
    preview_id: &Bound<'py, PyAny>,
    id: &Bound<'py, PyAny>,
    arm: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    error: &Bound<'py, PyAny>,
    rejected: &Bound<'py, PyType>,
    uncertain: &Bound<'py, PyType>,
) -> PyResult<Bound<'py, PyAny>> {
    let tag = id.extract::<String>().unwrap_or_default();
    if !(32..=36).contains(&tag.len())
        || !tag
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
    {
        return Err(denied(error, "操作编号无效"));
    }
    let previous = engine.call_method1("_previous_operation", (id, owner))?;
    if previous.is_truthy()? {
        return Ok(previous);
    }
    let previews = engine.getattr("previews")?;
    let preview = previews.call_method1("get", (preview_id,))?;
    if !preview.is_truthy()?
        || !preview.get_item("owner")?.eq(owner)?
        || preview.get_item("expires")?.le(clock.call0()?)?
    {
        return Err(denied(error, "预览已过期，请重新核对订单"));
    }
    let mut order = preview.get_item("order")?;
    let kind = preview.get_item("action")?;
    let acc = order.get_item("acc_id")?;
    let env = order.get_item("env")?;
    engine.call_method1("authorize", (owner, &acc, &env))?;
    let store = engine.call_method0("_log_store")?;
    let fence = Py::new(
        py,
        AccountFence {
            account: acc.clone().unbind(),
            env: env.clone().unbind(),
            error: error.clone().unbind(),
        },
    )?;
    engine.call_method1("_check_pending_operations", (&store, &fence))?;
    let place = kind.eq("PLACE")?;
    let cancel = kind.eq("CANCEL")?;
    let mut existing = py.None().into_bound(py);
    if !place {
        existing = engine.call_method1("find_order", (&acc, &env, order.get_item("order_id")?))?;
        let original = preview.get_item("original")?;
        for key in ["qty", "price", "aux_price", "order_type", "trd_side"] {
            if get(&existing, key)?.ne(get(&original, key)?)? {
                return Err(denied(error, "订单已被修改，请重新预览"));
            }
        }
    }
    if !cancel {
        engine
            .getattr("quote_cache")?
            .call_method1("pop", (order.get_item("code")?, py.None()))?;
        let checked = engine.call_method1("normalize", (&order,))?;
        if order.get_item("order_type")?.eq("MARKET")? {
            let change = checked
                .get_item("reference_price")?
                .div(order.get_item("reference_price")?)?
                .sub(1)?
                .call_method0("__abs__")?;
            if change.gt(0.01)? {
                return Err(denied(error, "市价参考价格变化超过 1%，请重新预览"));
            }
        }
        let merged = PyDict::new(py);
        merged.call_method1("update", (&order,))?;
        merged.call_method1("update", (checked,))?;
        order = merged.into_any();
        engine.call_method1("check_capacity", (&order, &existing))?;
    }
    engine.call_method1(
        "authorize",
        (owner, order.get_item("acc_id")?, order.get_item("env")?),
    )?;
    if preview.get_item("expires")?.le(clock.call0()?)? {
        return Err(denied(error, "校验耗时较长，预览已过期，请重新预览"));
    }
    check_arm(arm, clock, error)?;
    engine.call_method0("rate")?;
    check_arm(arm, clock, error)?;
    let payload = py.import("json")?.call_method1("dumps", (&order,))?;
    let reserved = engine.call_method1(
        "_reserve_operation",
        (
            &store,
            owner,
            id,
            &kind,
            &order,
            payload,
            clock.call0()?,
            &fence,
        ),
    )?;
    if !reserved.is_truthy()? {
        return engine.call_method1("_previous_operation", (id, owner));
    }
    previews.call_method1("pop", (preview_id, py.None()))?;
    let dispatch = engine.getattr("broker").and_then(|broker| {
        if place {
            broker.call_method1("place", (&order, format!("NMT:{tag}")))
        } else {
            broker.call_method1("modify", (&order, cancel))
        }
    });
    let (state, result) = match dispatch {
        Ok(data) => ("ACCEPTED", data),
        Err(exc) => {
            let (state, message) = if exc.is_instance(py, rejected) {
                ("REJECTED", exc.value(py).str()?.into_any())
            } else if exc.is_instance(py, uncertain) {
                let prefix = pyo3::types::PyString::new(py, "券商未明确确认：");
                (
                    "UNKNOWN",
                    prefix
                        .as_any()
                        .add(exc.value(py).str()?)?
                        .add("。请核对券商订单，不会自动重发。")?,
                )
            } else if exc.is_instance_of::<PyException>(py) {
                (
                    "UNKNOWN",
                    pyo3::types::PyString::new(
                        py,
                        "连接异常，结果待核对。系统不会自动重发此操作。",
                    )
                    .into_any(),
                )
            } else {
                return Err(exc);
            };
            let data = PyDict::new(py);
            data.set_item("message", message)?;
            (state, data.into_any())
        }
    };
    engine.call_method1("_settle_operation", (id, state, result))?;
    engine.call_method1("operation", (id,))
}

#[pyfunction]
pub fn trade_reconcile<'py>(
    py: Python<'py>,
    engine: &Bound<'py, PyAny>,
    id: &Bound<'py, PyAny>,
    error: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let op = engine.call_method1("operation", (id,))?;
    if !op.is_truthy()? {
        return Err(denied(error, "找不到操作流水"));
    }
    let order = op.get_item("payload")?;
    let account = order.get_item("acc_id")?;
    let env = order.get_item("env")?;
    engine.call_method1("account", (&account, &env))?;
    let rows = engine
        .getattr("broker")?
        .call_method1("orders", (&account, &env))?;
    let kind = op.get_item("kind")?;
    let mut found = None;
    for item in rows.try_iter()? {
        let row = item?;
        if kind.eq("PLACE")? {
            if !get(&row, "remark")?.eq(format!("NMT:{}", id.str()?))? {
                continue;
            }
            found = Some(row);
        } else {
            if !row
                .get_item("order_id")?
                .str()?
                .as_any()
                .eq(order.get_item("order_id")?)?
            {
                continue;
            }
            if row.is_truthy()? {
                let matches = if kind.eq("CANCEL")? {
                    let status = get(&row, "order_status")?;
                    status.hash()?;
                    matches!(
                        status.extract::<String>().as_deref(),
                        Ok("CANCELLED_ALL" | "CANCELLED_PART" | "FILLED_ALL")
                    )
                } else if kind.eq("MODIFY")? {
                    let value = |r: &Bound<'py, PyAny>, key: &str| -> PyResult<f64> {
                        let v = get(r, key)?;
                        if !v.is_truthy()? {
                            return Ok(0.);
                        }
                        crate::market_data::number(&v)
                    };
                    let mut same = true;
                    for key in ["qty", "price", "aux_price"] {
                        if value(&row, key)? != value(&order, key)? {
                            same = false;
                            break;
                        }
                    }
                    same
                } else {
                    false
                };
                if matches {
                    found = Some(row);
                }
            }
        }
        break; // Only the first matching broker identifier can settle this operation.
    }
    if let Some(row) = found {
        if row.is_truthy()? {
            let state = op.get_item("state")?;
            if state.eq("UNKNOWN")? || state.eq("SENDING")? {
                engine.call_method1(
                    "_settle_operation",
                    (id, "RECONCILED", PyList::new(py, [row])?),
                )?;
            }
        }
    }
    engine.call_method1("operation", (id,))
}
