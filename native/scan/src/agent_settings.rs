//! The embedded service uses the same credential update as the standalone HTTPS gateway.
use nas_market_trading::destination::{self, Gateway};
use pyo3::{prelude::*, types::PyDict};

#[pyfunction]
pub fn operator_webhook_url(value: &Bound<'_, PyAny>) -> bool {
    value
        .extract::<String>()
        .is_ok_and(|url| destination::webhook(&url))
}

#[pyfunction]
pub fn agent_setting_read<'py>(db: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
    let row = db
        .call_method1("execute", (destination::PUBLIC,))?
        .call_method0("fetchone")?;
    let out = PyDict::new(db.py());
    if row.is_truthy()? {
        for (index, name) in ["provider", "url", "agent", "has_token"].iter().enumerate() {
            out.set_item(name, row.get_item(index)?)?;
        }
    } else {
        out.set_item("provider", "server")?;
        out.set_item("url", "")?;
        out.set_item("agent", "")?;
        out.set_item("has_token", false)?;
    }
    if db
        .call_method1("execute", (destination::EXISTS,))?
        .call_method0("fetchone")?
        .is_truthy()?
    {
        let profiles = PyDict::new(db.py());
        for row in db
            .call_method1("execute", (destination::CHANNELS,))?
            .try_iter()?
        {
            let row = row?;
            let item = PyDict::new(db.py());
            for (i, key) in ["url", "agent", "has_token"].iter().enumerate() {
                item.set_item(key, row.get_item(i + 1)?)?;
            }
            profiles.set_item(row.get_item(0)?, item)?;
        }
        if profiles.len() > 1 || !profiles.contains("openclaw")? {
            out.set_item("profiles", profiles)?;
        }
    }
    Ok(out)
}

#[pyfunction]
pub fn agent_setting_save(
    db: &Bound<'_, PyAny>,
    provider: &str,
    url: &str,
    agent: &str,
    token: &str,
) -> PyResult<()> {
    let slot = destination::slot(provider);
    db.call_method1("execute", (destination::INIT,))?;
    db.call_method1("execute", (destination::PRESERVE,))?;
    let previous = db
        .call_method1("execute", (destination::PROFILE, (slot,)))?
        .call_method0("fetchone")?;
    let previous = if previous.is_truthy()? {
        Gateway {
            url: previous.get_item(0)?.extract()?,
            token: previous.get_item(1)?.extract()?,
            agent: previous.get_item(2)?.extract()?,
        }
    } else {
        Gateway::default()
    };
    let saved = previous
        .update(provider, url, token, agent)
        .map_err(|message| crate::settings::http_error(db.py(), 422, Some(message)))?;
    db.call_method1(
        "execute",
        (
            destination::STORE,
            (slot, &saved.url, &saved.token, &saved.agent),
        ),
    )?;
    db.call_method1(
        "execute",
        (
            destination::SAVE,
            (provider, saved.url, saved.token, saved.agent),
        ),
    )?;
    Ok(())
}

type Config = (String, String, String, String);

#[pyfunction]
pub fn agent_server_config(py: Python<'_>) -> PyResult<Config> {
    let getenv = py.import("os")?.getattr("getenv")?;
    let setting = |key: &str| -> PyResult<String> {
        getenv.call1((key, ""))?.call_method0("strip")?.extract()
    };
    let url = setting("OPENCLAW_BASE_URL")?;
    let token = setting("OPENCLAW_GATEWAY_TOKEN")?;
    let agent = setting("OPENCLAW_AGENT_ID")?;
    let provider = if url.is_empty() && token.is_empty() {
        "local"
    } else {
        "openclaw"
    };
    Ok((provider.into(), url, token, agent))
}

#[pyfunction]
pub fn agent_active_config(db: &Bound<'_, PyAny>) -> PyResult<Config> {
    let row = db
        .call_method1(
            "execute",
            ("SELECT provider,url,token,agent FROM plan_fill_settings WHERE id=1",),
        )?
        .call_method0("fetchone")?;
    if row.is_truthy()? {
        let provider = row.get_item(0)?;
        if !destination::protocol(&provider.extract::<String>()?).is_empty() {
            return Ok((
                provider.extract()?,
                row.get_item(1)?.extract()?,
                row.get_item(2)?.extract()?,
                row.get_item(3)?.extract()?,
            ));
        }
        if provider.eq("local")? {
            return Ok(("local".into(), String::new(), String::new(), String::new()));
        }
    }
    agent_server_config(db.py())
}
