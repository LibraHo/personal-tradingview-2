//! Market news cache, event alignment and plan checks. One worker per chart service.
use monitor::Monitor;
use pyo3::prelude::*;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, OnceLock},
};
mod analysis;
mod bridge;
mod feed;
mod monitor;
mod schedule;
mod watch;
#[cfg(test)]
mod test_schedule;

type Args = HashMap<String, String>;
type Reply = (u16, Value);
fn data_file(name: &str) -> PathBuf {
    let path = std::env::var_os("DB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/data/market.sqlite3"));
    path.with_file_name("market-news").join(name)
}
fn failure(code: u16, msg: &str) -> Reply {
    (code, json!({"error":msg}))
}

fn live(app: &Arc<Monitor>, args: &Args, quote: bool) -> Reply {
    let symbol = args.get("symbol").map(String::as_str).unwrap_or("");
    let category = if quote {
        "QUOTE"
    } else {
        args.get("type").map(String::as_str).unwrap_or("NEWS")
    };
    if symbol.len() != 9
        || !(symbol.starts_with("SH.") || symbol.starts_with("SZ."))
        || !symbol[3..].bytes().all(|v| v.is_ascii_digit())
        || !app.view().has_symbol(symbol)
        || (!quote && !matches!(category, "NEWS" | "NOTICE" | "RATING" | "ALL"))
    {
        return failure(400, "请选择已收录的沪深标的和有效资讯类型");
    }
    let job = schedule::single(symbol, category, &app.view().data);
    match app.run(job, false) {
        Ok(packet) => (200, packet),
        Err("busy" | "rate_limit") => failure(429, "当前正在采集或限频中，请稍后再试"),
        _ => failure(502, "OpenD 查询未完成，请检查连接或限频"),
    }
}
fn service() -> &'static Result<Arc<Monitor>, std::io::Error> {
    static SERVICE: OnceLock<Result<Arc<Monitor>, std::io::Error>> = OnceLock::new();
    SERVICE.get_or_init(|| {
        std::fs::create_dir_all(data_file(""))?;
        let app = Monitor::new("cache", None)?;
        app.start();
        analysis::Reviews::start(&app);
        Ok(app)
    })
}
fn execute(route: &str, query: &str, command: &str, agent: bool) -> Reply {
    let Ok(app) = service() else {
        return failure(503, "新闻缓存暂不可用");
    };
    let args: Args = form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let path = match route {
        "quotes" | "bars" | "quotes/live" => format!("/api/v1/{route}"),
        "" => "/api/v1/news".to_string(),
        _ => format!("/api/v1/news/{route}"),
    };
    if !command.is_empty() {
        if agent {
            return failure(405, "只读接口");
        }
        if route == "analysis" {
            let view = app.view();
            if let Err(e) = app.ai.control(
                command,
                args.get("id").and_then(|v| v.parse().ok()),
                args.get("revision").and_then(|v| v.parse().ok()),
                &view.data,
            ) {
                return failure(
                    if matches!(e, "busy" | "stale_snapshot") {
                        409
                    } else {
                        400
                    },
                    e,
                );
            }
            return (202, app.ai.status(&view.data));
        }
        if route != "collection" {
            return failure(400, "无效操作");
        }
        match command {
            "start" => app.set_running(true),
            "pause" => app.set_running(false),
            "market-trial" if app.market_trial() => (),
            "market-trial" => return failure(409, "请在盘中采集空闲时启动测试"),
            _ => return failure(400, "采集操作无效"),
        }
        return (200, app.report());
    }
    match route {
        "health" => (200, app.report()),
        "analysis/status" => (200, app.ai.status(&app.view().data)),
        "live" | "quotes/live" => live(app, &args, route == "quotes/live"),
        _ => {
            app.count_read();
            let view = app.view();
            if route == "snapshot" {
                return (200, view.data.clone());
            }
            match view.read(&path, &args) {
                Ok(mut v) => {
                    if agent && route != "plans" {
                        for row in v
                            .get_mut("rows")
                            .and_then(Value::as_array_mut)
                            .into_iter()
                            .flatten()
                        {
                            if let Some(r) = row.as_object_mut() {
                                r.remove("insights");
                            }
                        }
                    }
                    (200, v)
                }
                Err((code, msg)) => failure(code, msg),
            }
        }
    }
}
#[pyfunction]
fn news_request(
    py: Python<'_>,
    route: String,
    query: String,
    command: String,
    agent: bool,
) -> (u16, String) {
    py.allow_threads(move || {
        let (code, body) = execute(&route, &query, &command, agent);
        (code, body.to_string())
    })
}
#[pymodule]
fn nasmarket_news(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(watch::news_watch, m)?)?;
    m.add_function(wrap_pyfunction!(news_request, m)?)
}
