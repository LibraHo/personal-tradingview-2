//! Freeze only built-in route properties at listener startup. Third-party
//! providers can change identity or capabilities during the process lifetime.
use crate::{market_routes::attr, python_db::with_manager};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

type Obj<'py> = Bound<'py, PyAny>;

fn builtin(feed: &Obj<'_>) -> PyResult<bool> {
    let module = feed
        .getattr("provider")?
        .get_type()
        .getattr("__module__")?
        .extract::<String>()?;
    Ok(matches!(
        module.as_str(),
        "app.opend_market"
            | "app.market_data"
            | "app.tencent_archive"
            | "app.alpaca_data"
            | "app.market_analytics"
    ))
}

#[pyfunction]
pub fn scanner_feed_identity<'py>(routes: &Obj<'py>) -> PyResult<Obj<'py>> {
    for (_, feeds) in routes.getattr("routes")?.downcast::<PyDict>()? {
        for (_, feed) in feeds.downcast::<PyDict>()? {
            if !builtin(&feed)? {
                return Ok(routes.py().None().into_bound(routes.py()));
            }
        }
    }
    routes.getattr("identity")
}

#[pyfunction]
pub fn watchlist_sources<'py>(routes: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = routes.py();
    let out = PyDict::new(py);
    for market in ["CN", "US"] {
        let sources = PyList::empty(py);
        for cap in ["catalog", "names"] {
            let feed = routes.call_method1("for_market", (market, cap))?;
            if builtin(&feed)? {
                sources.append(feed.getattr("provider")?.getattr("source_id")?)?;
            } else {
                sources.append(py.None())?;
            }
        }
        out.set_item(market, sources)?;
    }
    Ok(out)
}

#[pyfunction]
pub fn chart_cache_config<'py>(main: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = main.py();
    let routes = main.getattr("market_data")?;
    let series = PyDict::new(py);
    let opening = PyDict::new(py);
    for (market, symbol) in [("US", "US.AAPL"), ("CN", "SH.600000")] {
        let feed = routes.call_method1("for_market", (symbol,))?;
        let provider = feed.getattr("provider")?;
        if !builtin(&feed)? {
            continue;
        }
        // Opening range uses the provider's raw label and period-independent
        // metadata, even if ordinary five-minute bars have a per-series label.
        let spec = PyDict::new(py);
        let label = match attr(&provider, "bar_label")? {
            Some(label) => label,
            None => py
                .import("os")?
                .call_method1("getenv", ("OPENING_RANGE_BAR_LABEL", "end"))?,
        };
        spec.set_item("label", label)?;
        spec.set_item("metadata", routes.call_method1("metadata", (symbol,))?)?;
        opening.set_item(market, spec)?;
        let archive = if provider.getattr("source_id")?.eq("tencent_archive")? {
            Some(
                provider
                    .getattr("directory")?
                    .call_method0("absolute")?
                    .str()?,
            )
        } else {
            None
        };
        if archive.is_none()
            && attr(&provider, "history_status")?
                .map(|v| v.is_truthy())
                .transpose()?
                .unwrap_or(false)
        {
            continue;
        }
        let default = feed.getattr("adjustment")?.extract::<String>()?;
        let bases = std::iter::once(default.as_str()).chain((default != "none").then_some("none"));
        for basis in bases {
            if !provider.getattr("adjustments")?.contains(basis)? {
                continue;
            }
            with_manager(&feed.call_method1("using_adjustment", (basis,))?, |_| {
                for period in main.getattr("PERIODS")?.try_iter()? {
                    let period = period?.extract::<String>()?;
                    let spec = PyDict::new(py);
                    for (field, callback) in [
                        ("default_days", "default_history_days"),
                        ("retention_days", "retention_days"),
                    ] {
                        spec.set_item(field, main.call_method1(callback, (&period, symbol))?)?;
                    }
                    if let Some(dir) = &archive {
                        spec.set_item("archive_dir", dir)?;
                    }
                    spec.set_item("label", feed.call_method1("time_label", (symbol, &period))?)?;
                    spec.set_item(
                        "metadata",
                        routes.call_method1("metadata", (symbol, &period))?,
                    )?;
                    series.set_item(format!("{market}:{period}:{basis}"), spec)?;
                }
                Ok(())
            })?;
        }
    }
    let out = PyDict::new(py);
    out.set_item("series", series)?;
    out.set_item("opening", opening)?;
    out.set_item("lookback", main.getattr("HISTORY_LOOKBACK_DAYS")?)?;
    out.set_item("refresh", main.getattr("REFRESH")?)?;
    let indicators = PyDict::new(py);
    let version = py.version_info();
    indicators.set_item("compensated", (version.major, version.minor) == (3, 12))?;
    for family in ["advanced", "extra"] {
        indicators.set_item(
            family,
            py.import(format!("app.{family}_indicators"))?
                .getattr("DEFAULTS")?,
        )?;
    }
    out.set_item("indicators", indicators)?;
    Ok(out)
}
