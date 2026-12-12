//! Qot_GetStaticInfo for symbol searches and name-cache misses. The SDK owns
//! the session. Only the three fields used by these readers leave the decoder.
use crate::{opend_order_flow::label, opend_packet::opend_pack_quote};
use nas_market_opend::{order_flow, snapshot::Security, trading_quote};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};
type Obj<'py> = Bound<'py, PyAny>;

#[pyclass(frozen)]
pub(crate) struct Names {
    pub rows: Vec<(String, String, bool)>,
}

#[pyfunction]
fn pack<'py>(
    py: Python<'py>,
    market: &str,
    stock_type: &str,
    code_list: &Bound<'py, PyList>,
    conn_id: &Obj<'py>,
    security_firm: &Obj<'py>,
) -> PyResult<(i32, Obj<'py>, Obj<'py>, u32, u32)> {
    let constants = py.import("moomoo.common.constant")?;
    let utils = py.import("moomoo.common.utils")?;
    let mut codes = Vec::with_capacity(code_list.len());
    let (market, kind) = if code_list.is_empty() {
        let number = |name: &str, value: &str| -> PyResult<i32> {
            let pair = constants
                .getattr(name)?
                .call_method1("to_number", (value,))?;
            if !pair.get_item(0)?.is_truthy()? {
                return Err(PyValueError::new_err("unknown directory"));
            }
            pair.get_item(1)?.extract()
        };
        (
            number("Market", market)?,
            number("SecurityType", stock_type)?,
        )
    } else {
        let split = utils.getattr("split_stock_str")?;
        for symbol in code_list.iter() {
            let reply = split.call1((symbol,))?;
            if reply.get_item(0)?.ne(0)? {
                return Ok((-1, reply.get_item(1)?, py.None().into_bound(py), 0, 0));
            }
            let (market, code) = reply.get_item(1)?.extract()?;
            codes.push(Security { market, code });
        }
        (0, 0)
    };
    let firm = constants
        .getattr("SecurityFirm")?
        .call_method1("to_number", (security_firm,))?;
    let firm = if firm.get_item(0)?.is_truthy()? {
        Some(firm.get_item(1)?.extract()?)
    } else {
        None
    };
    let bytes = trading_quote::static_batch(market, kind, codes, firm);
    let request = py
        .import("moomoo.common.pb.Qot_GetStaticInfo_pb2")?
        .getattr("Request")?;
    let protocol = constants
        .getattr("ProtoId")?
        .getattr("Qot_GetStaticInfo")?
        .extract()?;
    opend_pack_quote(
        py,
        &PyBytes::new(py, &bytes),
        &request,
        protocol,
        conn_id,
        0,
        utils.as_any(),
    )
}

#[pyfunction]
fn unpack(message: &Obj<'_>) -> PyResult<(i32, String, Option<Names>)> {
    let py = message.py();
    let raw = message.call_method0("SerializePartialToString")?;
    let bytes = raw.downcast::<PyBytes>()?.as_bytes();
    let page = match py
        .allow_threads(|| order_flow::decode::<trading_quote::StaticPage>(bytes))
        .map_err(|e| PyValueError::new_err(e.to_string()))?
    {
        Ok(page) => page,
        Err(detail) => return Ok((-1, detail, None)),
    };
    let markets = py
        .import("moomoo.common.constant")?
        .call_method0("Market")?
        .getattr("number_dic")?;
    let markets = markets.downcast::<PyDict>()?;
    let mut prefixes = std::collections::HashMap::new();
    let mut rows = Vec::with_capacity(page.rows.len());
    for item in page.rows {
        let basic = item.basic;
        let market = basic.security.market;
        let prefix = match prefixes.entry(market) {
            std::collections::hash_map::Entry::Occupied(v) => v.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(label(py, markets, Some(market))?.extract::<String>()?)
            }
        };
        // The SDK maps an absent flag to the truthy sentinel 'N/A'. Only
        // an explicit false is eligible for an active directory listing.
        rows.push((
            format!("{prefix}.{}", basic.security.code),
            basic.name,
            basic.delisting == Some(false),
        ));
    }
    Ok((0, String::new(), Some(Names { rows })))
}

pub(crate) fn query<'py>(
    ctx: &Obj<'py>,
    args: &Bound<'py, PyDict>,
) -> PyResult<(Obj<'py>, Obj<'py>)> {
    let py = ctx.py();
    let market = args.as_any().get_item("market")?;
    if !py
        .import("app.opend_order_flow")?
        .call_method1("supported", (ctx, &market, "get_stock_basicinfo"))?
        .is_truthy()?
    {
        return ctx
            .call_method("get_stock_basicinfo", (), Some(args))?
            .extract();
    }
    let call = ctx.call_method1(
        "_get_sync_query_processor",
        (wrap_pyfunction!(pack, py)?, wrap_pyfunction!(unpack, py)?),
    )?;
    let kwargs = args.copy()?;
    kwargs.call_method1("setdefault", ("stock_type", "STOCK"))?;
    let codes = args.call_method1("get", ("code_list",))?;
    let codes = py
        .import("moomoo.common.utils")?
        .call_method1("unique_and_normalize_list", (codes,))?;
    kwargs.set_item("code_list", codes)?;
    kwargs.set_item("conn_id", ctx.call_method0("get_sync_conn_id")?)?;
    kwargs.set_item("security_firm", ctx.call_method0("get_security_firm")?)?;
    let reply = call.call((), Some(&kwargs))?;
    let status = reply.get_item(0)?;
    let body = reply.get_item(if status.eq(0)? { 2 } else { 1 })?;
    Ok((status, body))
}
