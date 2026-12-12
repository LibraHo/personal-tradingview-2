//! Eastmoney's page count refers to raw records. Coverage counts unique SH/SZ codes.
use crate::market_routes::attr;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString},
};

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn analytics_feeds<'py>(
    service: &Obj<'py>,
    select: &Obj<'py>,
    fallback: &Obj<'py>,
) -> PyResult<(Obj<'py>, Obj<'py>, Obj<'py>)> {
    let py = service.py();
    let feed = attr(service, "main")?
        .map(|main| attr(&main, "market_data"))
        .transpose()?
        .flatten()
        .unwrap_or_else(|| py.None().into_bound(py));
    let selected = select.call1((&feed, "CN", "limit_pool"))?;
    // Only an unconfigured single-feed setup may use the public fallback.
    // An explicit route must report missing features and permission failures.
    let routed = !selected.is(&feed)
        || (selected.is_truthy()?
            && attr(&selected.getattr("provider")?, "limit_pool")?
                .is_some_and(|f| f.is_callable()));
    let (source, pool) = if routed {
        (
            selected.getattr("provider")?.getattr("source_id")?,
            selected,
        )
    } else {
        (fallback.getattr("source_id")?, py.None().into_bound(py))
    };
    let snapshots = select.call1((feed, "CN", "snapshots"))?;
    Ok((source, pool, snapshots))
}

#[pyfunction]
pub fn analytics_read_pool<'py>(
    host: &Obj<'py>,
    kind: &Obj<'py>,
    day: &Obj<'py>,
    fallback: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let feed = host.getattr("pool_feed")?;
    let method = if feed.is_truthy()? {
        feed.call_method1("feature", ("limit_pool",))?
    } else {
        fallback.getattr("limit_pool")?
    };
    let result = method.call1((kind, day))?;
    crate::limit_feedback::checked_limit_pool(&result, day, &host.getattr("pool_source")?)
}

#[pyfunction]
pub fn limit_pool_params<'py>(
    endpoint: &str,
    day: &Obj<'py>,
    page: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let sort = match endpoint {
        "getTopicDTPool" => "fund:asc",
        "getTopicQSPool" => "zdp:desc",
        _ => "fbt:asc",
    };
    let params = PyDict::new(day.py());
    params.set_item("ut", "7eea3edcaed734bea9cbfc24409ed989")?;
    params.set_item("dpt", "wz.ztzt")?;
    params.set_item("Pageindex", page)?;
    params.set_item("pagesize", 100)?;
    params.set_item("sort", sort)?;
    params.set_item("date", day.call_method1("replace", ("-", ""))?)?;
    Ok(params)
}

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
