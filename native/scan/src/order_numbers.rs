//! Exact ticket-number checks. Use the caller's Decimal context so source
//! installations, existing journals and adapters accept the same inputs.
use crate::order_preview::denied;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBool};

struct DecimalContext<'py> {
    module: Bound<'py, PyModule>,
    decimal: Bound<'py, PyAny>,
    error: Bound<'py, PyAny>,
}

impl<'py> DecimalContext<'py> {
    fn new(py: Python<'py>) -> PyResult<Self> {
        let module = py.import("decimal")?;
        Ok(Self {
            decimal: module.getattr("Decimal")?,
            error: py.import("app.trading")?.getattr("TradeError")?,
            module,
        })
    }

    fn number(
        &self,
        value: &Bound<'py, PyAny>,
        name: &str,
        positive: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let invalid = || denied(&self.error, &format!("{name}须为有效数字"));
        if value.is_instance_of::<PyBool>() {
            return Err(invalid());
        }
        let convert = || self.decimal.call1((value.str()?,));
        let n = match convert() {
            Ok(n) => n,
            Err(e)
                if e.is_instance_of::<PyValueError>(value.py())
                    || e.matches(value.py(), self.module.getattr("InvalidOperation")?)? =>
            {
                return Err(invalid())
            }
            Err(e) => return Err(e),
        };
        if !n.call_method0("is_finite")?.is_truthy()?
            || n.call_method0("__abs__")?.gt(100_000_000)?
            || (positive && n.le(0)?)
        {
            return Err(denied(&self.error, &format!("{name}超出允许范围")));
        }
        Ok(n)
    }
}

#[pyfunction]
#[pyo3(signature=(value,name,positive=true))]
pub fn trade_number<'py>(
    py: Python<'py>,
    value: &Bound<'py, PyAny>,
    name: &str,
    positive: bool,
) -> PyResult<Bound<'py, PyAny>> {
    DecimalContext::new(py)?.number(value, name, positive)
}

#[pyfunction]
#[pyo3(signature=(value,name="价格"))]
pub fn trade_price(py: Python<'_>, value: &Bound<'_, PyAny>, name: &str) -> PyResult<f64> {
    let ctx = DecimalContext::new(py)?;
    let n = ctx.number(value, name, true)?;
    let precision = ctx
        .decimal
        .call1((if n.ge(1)? { ".01" } else { ".0001" },))?;
    if !n.eq(n.call_method1("quantize", (precision,))?)? {
        return Err(denied(
            &ctx.error,
            &format!("{name}精度不正确：1 美元及以上最多两位小数，否则最多四位"),
        ));
    }
    n.extract()
}
