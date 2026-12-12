//! Business rules for both a single provider and the per-capability route table.
//! Each capability owns its own task-local price basis, including during nested reads.
use crate::{
    market_data::{fetch_quote_history, normalize_snapshots, quote_bars},
    market_routes::*,
};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PySet},
};

type Obj<'py> = Bound<'py, PyAny>;

fn labels(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    Ok(py
        .import("app.market_data")?
        .getattr("ADJUSTMENTS")?
        .downcast_into()?)
}

#[pyclass(subclass)]
pub struct MarketFeed {
    #[pyo3(get, set)]
    provider: Py<PyAny>,
    #[pyo3(get)]
    _adjustment: Py<PyAny>,
    #[pyo3(get, set)]
    save: Py<PyAny>,
}

#[pyclass]
struct PriceBasis {
    feed: Py<MarketFeed>,
    basis: Py<PyAny>,
    token: Option<Py<PyAny>>,
}

#[pymethods]
impl PriceBasis {
    fn __enter__(&mut self, py: Python<'_>) -> PyResult<()> {
        if self.token.is_some() {
            return Err(PyValueError::new_err("price context already entered"));
        }
        self.token = Some(
            self.feed
                .call_method1(py, "_select_basis", (&self.basis,))?,
        );
        Ok(())
    }

    fn __exit__(
        &mut self,
        py: Python<'_>,
        _kind: &Obj<'_>,
        _value: &Obj<'_>,
        _trace: &Obj<'_>,
    ) -> PyResult<()> {
        if let Some(token) = self.token.take() {
            self.feed
                .bind(py)
                .getattr("_adjustment")?
                .call_method1("reset", (token,))?;
        }
        Ok(())
    }
}

#[pymethods]
impl MarketFeed {
    #[new]
    #[pyo3(signature=(provider,adjustment,save,*,history=true))]
    fn new(
        provider: &Obj<'_>,
        adjustment: &Obj<'_>,
        save: &Obj<'_>,
        history: bool,
    ) -> PyResult<Self> {
        let py = provider.py();
        let source = provider.getattr("source_id")?.extract::<String>()?;
        if !(1..=64).contains(&source.len())
            || !source
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
        {
            return Err(PyValueError::new_err("行情源需要稳定的 source_id"));
        }
        if !labels(provider.py())?.contains(adjustment)?
            || history
                && !attr(provider, "adjustments")?
                    .map(|a| a.contains(adjustment))
                    .transpose()?
                    .unwrap_or(false)
        {
            return Err(PyValueError::new_err(format!(
                "{source} 不支持复权口径 {}",
                adjustment.str()?
            )));
        }
        let options = PyDict::new(py);
        options.set_item("default", adjustment)?;
        let basis = py.import("contextvars")?.call_method(
            "ContextVar",
            ("price_adjustment",),
            Some(&options),
        )?;
        Ok(Self {
            provider: provider.clone().unbind(),
            _adjustment: basis.unbind(),
            save: save.clone().unbind(),
        })
    }

    fn using_adjustment(slf: Py<Self>, basis: Py<PyAny>) -> PriceBasis {
        PriceBasis {
            feed: slf,
            basis,
            token: None,
        }
    }

    #[getter]
    fn adjustment<'py>(slf: &Bound<'py, Self>) -> PyResult<Obj<'py>> {
        slf.getattr("_adjustment")?.call_method0("get")
    }

    fn _select_basis<'py>(slf: &Bound<'py, Self>, basis: &Obj<'py>) -> PyResult<Obj<'py>> {
        let provider = slf.getattr("provider")?;
        if !provider.getattr("adjustments")?.contains(basis)? {
            return Err(PyValueError::new_err(format!(
                "{} 不支持{}",
                provider.getattr("source_id")?.str()?,
                labels(slf.py())?.as_any().get_item(basis)?.str()?
            )));
        }
        slf.getattr("_adjustment")?.call_method1("set", (basis,))
    }

    fn time_label<'py>(slf: &Bound<'py, Self>, symbol: &str, period: &str) -> PyResult<Obj<'py>> {
        let py = slf.py();
        if !period.ends_with('m') || (period == "240m" && !symbol.starts_with("US.")) {
            return Ok("date".into_pyobject(py)?.into_any());
        }
        let provider = slf.getattr("provider")?;
        if let Some(series) = attr(&provider, "time_label")? {
            if series.is_truthy()? {
                return series.call1((symbol, period));
            }
        }
        Ok(attr(&provider, "bar_label")?.unwrap_or("start".into_pyobject(py)?.into_any()))
    }

    fn feature<'py>(slf: &Bound<'py, Self>, name: &str) -> PyResult<Obj<'py>> {
        let provider = slf.getattr("provider")?;
        if let Some(method) = attr(&provider, name)?.filter(|m| m.is_callable()) {
            return Ok(method);
        }
        let label = slf
            .py()
            .import("app.market_data")?
            .getattr("FEATURE_LABELS")?
            .call_method1("get", (name, name))?;
        Err(PyValueError::new_err(format!(
            "行情源 {} 未提供{}",
            provider.getattr("source_id")?.str()?,
            label.str()?
        )))
    }

    #[getter]
    fn live(slf: &Bound<'_, Self>) -> PyResult<bool> {
        let Some(bases) = attr(&slf.getattr("provider")?, "live_adjustments")? else {
            return Ok(false);
        };
        bases.contains(slf.getattr("adjustment")?)
    }

    #[pyo3(signature=(symbol_or_market,capability="history"))]
    fn for_market<'py>(
        slf: Bound<'py, Self>,
        symbol_or_market: &Obj<'py>,
        capability: &str,
    ) -> Bound<'py, Self> {
        let _ = (symbol_or_market, capability);
        slf
    }

    #[pyo3(signature=(symbol=None,period=None))]
    fn metadata<'py>(
        slf: &Bound<'py, Self>,
        symbol: Option<&Obj<'py>>,
        period: Option<&Obj<'py>>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let _ = (symbol, period);
        let py = slf.py();
        let result = PyDict::new(py);
        let provider = slf.getattr("provider")?;
        let id = provider.getattr("source_id")?;
        let basis = slf.getattr("adjustment")?;
        result.set_item("provider", &id)?;
        result.set_item("live_provider", id)?;
        result.set_item("adjustment", &basis)?;
        result.set_item("adjustment_label", labels(py)?.as_any().get_item(&basis)?)?;
        result.set_item("live_supported", slf.getattr("live")?)?;
        result.set_item(
            "historical_chips",
            attr(&provider, "historical_chips")?
                .is_some_and(|v| v.is(&pyo3::types::PyBool::new(py, true))),
        )?;
        Ok(result)
    }

    #[pyo3(signature=(key,days,end_date=None))]
    fn history<'py>(
        slf: &Bound<'py, Self>,
        key: &Obj<'py>,
        days: &Obj<'py>,
        end_date: Option<Obj<'py>>,
    ) -> PyResult<usize> {
        let py = slf.py();
        let now = py.import("time")?.call_method0("time")?.extract()?;
        fetch_quote_history(
            py,
            slf.as_any(),
            key,
            days,
            &end_date.unwrap_or_else(|| py.None().into_bound(py)),
            now,
            None,
            None,
            true,
        )
    }

    fn opening_five<'py>(
        slf: &Bound<'py, Self>,
        symbol: &str,
        day: &str,
    ) -> PyResult<Bound<'py, PyList>> {
        let py = slf.py();
        let key = (symbol, "5m", "regular").into_pyobject(py)?;
        let date = py
            .import("datetime")?
            .getattr("date")?
            .call_method1("fromisoformat", (day,))?;
        let rows =
            Self::feature(slf, "fetch_bars")?.call1((&key, 0, date, slf.getattr("adjustment")?))?;
        quote_bars(
            py,
            &rows,
            key.as_any(),
            &py.None().into_bound(py),
            slf.as_any(),
            None,
            None,
            true,
        )
    }

    fn snapshots<'py>(
        slf: &Bound<'py, Self>,
        symbols: &Obj<'py>,
    ) -> PyResult<(Bound<'py, PyList>, Obj<'py>)> {
        let py = slf.py();
        let (rows, stale): (Obj, Obj) = Self::feature(slf, "snapshots")?
            .call1((symbols,))?
            .extract()?;
        let requested = py.get_type::<PySet>().call1((symbols,))?;
        Ok((
            normalize_snapshots(
                py,
                &rows,
                requested.downcast()?,
                &slf.getattr("provider")?.getattr("source_id")?,
            )?,
            stale,
        ))
    }
}

#[pyclass(subclass)]
pub struct MarketRouter {
    #[pyo3(get, set)]
    routes: Py<PyDict>,
}
#[pymethods]
impl MarketRouter {
    #[new]
    fn new<'py>(
        py: Python<'py>,
        default: &Obj<'py>,
        basis: &Obj<'py>,
        config: &Obj<'py>,
        builtins: &Bound<'py, PyDict>,
        save: &Obj<'py>,
    ) -> PyResult<Self> {
        let module = py.import("app.market_data")?;
        let routes = market_route_table(
            py,
            default,
            basis,
            config,
            builtins,
            save,
            module.getattr("CAPABILITIES")?.extract()?,
            &module.getattr("MarketData")?,
            &module.getattr("load_provider")?,
        )?;
        Ok(Self {
            routes: routes.unbind(),
        })
    }

    #[pyo3(signature=(symbol_or_market,capability="history"))]
    fn for_market<'py>(
        slf: &Bound<'py, Self>,
        symbol_or_market: &Obj<'py>,
        capability: &str,
    ) -> PyResult<Obj<'py>> {
        slf.getattr("routes")?
            .get_item(market_of(symbol_or_market)?)?
            .get_item(capability)
    }
    fn configured_providers<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyList>> {
        market_providers(slf.py(), slf.getattr("routes")?.downcast()?)
    }
    fn route_identities<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyDict>> {
        market_identities(slf.py(), slf.getattr("routes")?.downcast()?)
    }
    #[getter]
    fn identity<'py>(slf: &Bound<'py, Self>) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let ids = Self::route_identities(slf)?;
        for (market, row) in &ids {
            row.set_item(
                "adjustment",
                slf.call_method1("for_market", (market,))?
                    .getattr("adjustment")?,
            )?;
        }
        let opts = PyDict::new(py);
        opts.set_item("sort_keys", true)?;
        opts.set_item("separators", (",", ":"))?;
        py.import("json")?.call_method("dumps", (ids,), Some(&opts))
    }
    #[pyo3(signature=(symbol,period=None))]
    fn metadata<'py>(
        slf: &Bound<'py, Self>,
        symbol: &Obj<'py>,
        period: Option<Obj<'py>>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = slf.py();
        let market = market_of(symbol)?;
        let history = slf.call_method1("for_market", (market,))?;
        let live = slf.call_method1("for_market", (market, "live"))?;
        market_metadata(
            py,
            &history,
            &live,
            &symbol.extract::<String>()?,
            &period.unwrap_or_else(|| py.None().into_bound(py)),
            &labels(py)?,
        )
    }
    #[pyo3(signature=(key,days,end_date=None))]
    fn history<'py>(
        slf: &Bound<'py, Self>,
        key: &Obj<'py>,
        days: &Obj<'py>,
        end_date: Option<Obj<'py>>,
    ) -> PyResult<Obj<'py>> {
        slf.call_method1("for_market", (key.get_item(0)?,))?
            .call_method1("history", (key, days, end_date))
    }
    fn opening_five<'py>(
        slf: &Bound<'py, Self>,
        symbol: &Obj<'py>,
        day: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        slf.call_method1("for_market", (symbol,))?
            .call_method1("opening_five", (symbol, day))
    }
    fn batches<'py>(
        slf: &Bound<'py, Self>,
        symbols: &Obj<'py>,
        capability: &str,
    ) -> PyResult<Bound<'py, PyList>> {
        market_batches(slf.py(), &slf.getattr("for_market")?, symbols, capability)
    }
    fn snapshots<'py>(
        slf: &Bound<'py, Self>,
        symbols: &Obj<'py>,
    ) -> PyResult<(Bound<'py, PyList>, Py<PyAny>)> {
        market_batch_quotes(
            slf.py(),
            &Self::batches(slf, symbols, "snapshots")?,
            symbols,
        )
    }
}
