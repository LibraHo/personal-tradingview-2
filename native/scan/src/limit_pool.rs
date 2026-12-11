//! Eastmoney's page count refers to raw records. Coverage counts unique SH/SZ codes.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString},
};

fn get<'py>(r: &Bound<'py, PyAny>, k: &str) -> PyResult<Bound<'py, PyAny>> {
    r.call_method1("get", (k,))
}

fn seal_ratio<'py>(
    py: Python<'py>,
    funds: &Bound<'py, PyAny>,
    base: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    if funds.is_none() || !base.is_truthy()? || !base.gt(0)? {
        Ok(py.None().into_bound(py))
    } else {
        100_u8.into_pyobject(py)?.as_any().mul(funds)?.div(base)
    }
}

#[pyfunction]
pub fn limit_pool<'py>(
    py: Python<'py>,
    endpoint: &str,
    day: &Bound<'py, PyString>,
    fetch: &Bound<'py, PyAny>,
    sleep: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let requested = day.call_method1("replace", ("-", ""))?;
    let rows = PyDict::new(py);
    let mut page = 0;
    let (total, latest) = loop {
        let raw = fetch.call1((endpoint, day, page))?;
        let data = get(&raw, "data")?;
        if !get(&raw, "rc")?.eq(0)?
            || !data.is_instance_of::<PyDict>()
            || data
                .call_method1("get", ("qdate", ""))?
                .str()?
                .as_any()
                .lt(&requested)?
        {
            return Err(PyValueError::new_err(format!(
                "{endpoint} 数据缺失或交易日期不符"
            )));
        }
        let total = py.get_type::<PyInt>().call1((data.get_item("tc")?,))?;
        let before = rows.len();
        let records = get(&data, "pool")?;
        let empty = PyList::empty(py);
        let records = if records.is_none() && total.eq(0)? {
            &empty
        } else {
            records
                .downcast::<PyList>()
                .map_err(|_| PyValueError::new_err(format!("{endpoint} 名单不完整")))?
        };
        // If fewer than 100 records arrived, that page must reach the reported total.
        if records.len() < 100 && total.gt(page * 100 + records.len())? {
            return Err(PyValueError::new_err(format!("{endpoint} 名单不完整")));
        }
        for r in records {
            let code = r.call_method1("get", ("c", ""))?.str()?;
            let market = get(&r, "m")?;
            if !market.eq(0)? && !market.eq(1)? {
                continue;
            }
            let prefix = if market.eq(1)? { "SH." } else { "SZ." };
            let symbol = PyString::new(py, prefix).as_any().add(code)?;
            let item = PyDict::new(py);
            item.set_item("symbol", &symbol)?;
            item.set_item("name", r.call_method1("get", ("n", ""))?)?;
            for (key, source) in [
                ("change", "zdp"),
                ("streak", "lbc"),
                ("reopen_count", "zbc"),
                ("industry", "hybk"),
                ("turnover_amount", "amount"),
                ("turnover_pct", "hs"),
                ("float_market_cap", "ltsz"),
            ] {
                item.set_item(key, get(&r, source)?)?;
            }
            let funds = get(&r, "fund")?;
            item.set_item(
                "seal_to_turnover_pct",
                seal_ratio(py, &funds, &get(&r, "amount")?)?,
            )?;
            item.set_item(
                "seal_to_float_pct",
                seal_ratio(py, &funds, &get(&r, "ltsz")?)?,
            )?;
            item.set_item("first_seal", get(&r, "fbt")?)?;
            item.set_item("last_seal", get(&r, "lbt")?)?;
            item.set_item("sealed_funds", funds)?;
            let price = get(&r, "p")?;
            item.set_item(
                "price",
                if price.is_none() {
                    price
                } else {
                    price.div(1000)?
                },
            )?;
            rows.set_item(symbol, item)?;
        }
        if records.len() < 100 || total.le((page + 1) * 100)? {
            break (total, get(&data, "qdate")?);
        }
        if rows.len() == before {
            return Err(PyValueError::new_err("涨停池分页重复"));
        }
        page += 1;
        if page > 100 {
            return Err(PyValueError::new_err("涨停池分页超过上限"));
        }
        sleep.call1((0.3,))?;
    };
    let result = PyDict::new(py);
    result.set_item("rows", rows.values())?;
    result.set_item("source_total", &total)?;
    result.set_item("trade_date", day)?;
    result.set_item("upstream_latest_date", latest)?;
    result.set_item("updated", clock.call0()?)?;
    result.set_item(
        "coverage",
        if total.is_truthy()? {
            rows.len().into_pyobject(py)?.as_any().div(total)?
        } else {
            1_u8.into_pyobject(py)?.into_any()
        },
    )?;
    result.set_item("source", format!("Eastmoney {endpoint}"))?;
    Ok(result)
}
