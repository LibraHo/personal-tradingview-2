//! Scoped documentation for the installed HTTPS and market endpoints.
use crate::{chart_http::Body, trade_http::secure_headers};
use bytes::Bytes;
use hyper::{Response, StatusCode};
use indexmap::IndexMap;
use nas_market_trading::scopes;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

#[derive(Deserialize)]
struct Schema<'a> {
    #[serde(borrow, default)]
    paths: IndexMap<String, IndexMap<String, &'a RawValue>>,
}
#[derive(Serialize)]
struct Operation<'a> {
    source: &'static str,
    path: String,
    method: String,
    category: &'static str,
    auth: String,
    summary: &'a RawValue,
    description: &'a RawValue,
    operation: &'a RawValue,
}
fn items<'a>(
    raw: &'a RawValue,
    source: &'static str,
    empty: &'a RawValue,
) -> Option<Vec<Operation<'a>>> {
    let schema: Schema = serde_json::from_str(raw.get()).ok()?;
    let mut out = Vec::new();
    for (path, methods) in schema.paths {
        for (method, operation) in methods {
            let Some((category, auth)) = scopes::inventory(source, &path, &method) else {
                continue;
            };
            #[derive(Deserialize)]
            struct Labels<'a> {
                #[serde(borrow)]
                summary: Option<&'a RawValue>,
                #[serde(borrow)]
                description: Option<&'a RawValue>,
            }
            let labels: Labels = serde_json::from_str(operation.get()).ok()?;
            out.push(Operation {
                source,
                path: path.clone(),
                method: method.to_ascii_uppercase(),
                category,
                auth,
                summary: labels.summary.unwrap_or(empty),
                description: labels.description.unwrap_or(empty),
                operation,
            });
        }
    }
    Some(out)
}
pub fn response(local: &[u8], remote: Result<Bytes, &str>) -> Option<Response<Body>> {
    let local: &RawValue = serde_json::from_slice(local).ok()?;
    let empty = serde_json::value::to_raw_value("").ok()?;
    let mut rows = items(local, "https", &empty)?;
    let mut schemas = IndexMap::from([("https", local)]);
    let mut errors = Vec::new();
    match remote
        .as_ref()
        .map_err(|v| *v)
        .and_then(|b| serde_json::from_slice::<&RawValue>(b).map_err(|_| "JSONDecodeError"))
    {
        Ok(market) => {
            rows.extend(items(market, "market", &empty)?);
            schemas.insert("market", market);
        }
        Err(class) => errors.push(format!("行情接口目录加载失败：{class}")),
    }
    #[derive(Serialize)]
    struct Socket {
        path: &'static str,
        source: &'static str,
        auth: &'static str,
    }
    #[derive(Serialize)]
    struct Inventory<'a> {
        items: Vec<Operation<'a>>,
        schemas: IndexMap<&'static str, &'a RawValue>,
        errors: Vec<String>,
        websockets: [Socket; 2],
    }
    let body = serde_json::to_vec(&Inventory {
        items: rows,
        schemas,
        errors,
        websockets: [
            Socket {
                path: "/api/stream",
                source: "market",
                auth: "可信内网行情推送",
            },
            Socket {
                path: "/api/market/stream",
                source: "https",
                auth: "HTTPS 登录会话",
            },
        ],
    })
    .ok()?;
    let mut res = crate::chart_http::response(StatusCode::OK, "application/json", body);
    secure_headers(&mut res);
    Some(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    #[tokio::test]
    async fn missing_market_retains_the_https_inventory_and_error_class() {
        let local=br#"{"paths":{"/health":{"get":{"summary":"health"}},"/docs":{"get":{}},"/api/trade/lock":{"post":{}}}}"#;
        for (remote, class) in [
            (Err("HTTPError"), "HTTPError"),
            (Ok(Bytes::from_static(b"{")), "JSONDecodeError"),
        ] {
            let reply = response(local, remote).unwrap();
            let data: serde_json::Value =
                serde_json::from_slice(&reply.collect().await.unwrap().to_bytes()).unwrap();
            let rows = data["items"].as_array().unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0]["summary"], "health");
            assert_eq!(rows[1]["auth"], "HTTPS 登录会话 + CSRF");
            assert!(data["schemas"].get("market").is_none());
            assert_eq!(data["errors"][0], format!("行情接口目录加载失败：{class}"));
        }
    }
}
