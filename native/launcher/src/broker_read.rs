//! Authenticated quote and account queries. The private broker worker keeps the same
//! serialized connection and queue as the trading commands; HTTP shaping lives here.
use crate::{
    chart_http::{response, Body},
    trade_http::{internal_error, secure_error, secure_headers},
};
use hyper::{Response, StatusCode};
use indexmap::IndexMap;
use serde_json::{value::RawValue, Value};
use std::{collections::HashMap, io, path::Path};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};

enum Shape {
    Value,
    Accounts,
    Journal,
}
struct Query {
    method: &'static str,
    fields: &'static [&'static str],
    shape: Shape,
}
impl Query {
    fn route(path: &str, opend: bool) -> Option<Self> {
        let (method, fields, shape): (_, &[_], _) = match path.strip_prefix("/api/trade/")? {
            "opend/status" if opend => ("opend_status", &[], Shape::Value),
            "opend/captcha" if opend => ("opend_captcha", &[], Shape::Value),
            "strategies" => ("strategy_list", &[], Shape::Value),
            "strategies/events" => ("strategy_events", &["id"], Shape::Value),
            "state" => ("state", &[], Shape::Value),
            "accounts" => ("accounts", &[], Shape::Accounts),
            "presets" => ("preferences", &[], Shape::Value),
            "journal" => ("journal", &["acc_id", "env"], Shape::Journal),
            "snapshot" => ("snapshot", &["acc_id", "env"], Shape::Value),
            "quote" => ("quote", &["code"], Shape::Value),
            "options" => ("option_chain", &["code", "expiry"], Shape::Value),
            "options/nearest" => (
                "nearest_option",
                &["code", "expiry", "direction"],
                Shape::Value,
            ),
            "options/size" => (
                "option_size",
                &["acc_id", "env", "code", "side", "fraction", "price"],
                Shape::Value,
            ),
            _ => return None,
        };
        Some(Self {
            method,
            fields,
            shape,
        })
    }
    fn result(&self, bytes: Vec<u8>) -> Option<Vec<u8>> {
        match self.shape {
            Shape::Value => Some(bytes),
            Shape::Accounts => Some([b"{\"accounts\":".as_slice(), &bytes, b"}"].concat()),
            Shape::Journal => {
                let mut records: Vec<IndexMap<String, Box<RawValue>>> =
                    serde_json::from_slice(&bytes).ok()?;
                for record in &mut records {
                    record.shift_remove("owner");
                }
                Some(
                    [
                        b"{\"operations\":".as_slice(),
                        &serde_json::to_vec(&records).ok()?,
                        b"}",
                    ]
                    .concat(),
                )
            }
        }
    }
}

pub(super) async fn exchange(socket: &Path, request: &[u8]) -> io::Result<(u16, Vec<u8>)> {
    let mut connection = UnixStream::connect(socket).await?;
    connection.write_u32(request.len() as u32).await?;
    connection.write_all(request).await?;
    let status = connection.read_u16().await?;
    let mut bytes = Vec::new();
    connection.read_to_end(&mut bytes).await?;
    Ok((status, bytes))
}

pub async fn read(
    socket: &Path,
    path: &str,
    query: &str,
    cookie: &str,
    opend: bool,
) -> Option<Response<Body>> {
    let operation = Query::route(path, opend)?;
    let params: HashMap<_, _> = form_urlencoded::parse(query.as_bytes()).collect();
    let mut args = Vec::new();
    if operation.method == "state" {
        args.push(Value::from(nas_market_trading::gateway::owner(cookie)));
    }
    for &key in operation.fields {
        let value = match params.get(key) {
            Some(v) => v.as_ref(),
            None if key == "expiry" && operation.method == "option_chain" => "",
            None => return Some(secure_error(422, "请求字段或格式不正确")),
        };
        if key == "code" && operation.method != "quote" {
            // The worker applies its installed Unicode tables for non-ASCII symbols.
            args.push(Value::from(if value.is_ascii() {
                value.to_ascii_uppercase()
            } else {
                value.to_owned()
            }));
        } else if key == "price" {
            // Pass special spellings to the same numeric adapter used by the API model.
            args.push(
                value
                    .parse::<f64>()
                    .ok()
                    .filter(|p| p.is_finite())
                    .map(Value::from)
                    .unwrap_or_else(|| Value::from(value)),
            );
        } else {
            args.push(Value::from(value));
        }
    }
    let request = serde_json::to_vec(&(operation.method, args)).ok()?;
    if request.len() > nas_market_trading::worker_protocol::MAX_REQUEST {
        return None;
    }
    let Ok((status, bytes)) = exchange(&socket.with_file_name("broker-read.sock"), &request).await
    else {
        return Some(internal_error());
    };
    let bytes = if status == 200 {
        match operation.result(bytes) {
            Some(b) => b,
            None => return Some(internal_error()),
        }
    } else {
        bytes
    };
    let mut res = response(
        StatusCode::from_u16(status).ok()?,
        "application/json",
        bytes,
    );
    secure_headers(&mut res);
    Some(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use tokio::net::UnixListener;

    #[tokio::test]
    async fn dispatch_reads_without_http_worker_and_preserve_ledger_values() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("http.sock");
        let listener = UnixListener::bind(dir.path().join("broker-read.sock")).unwrap();
        assert!(Query::route("/api/trade/opend/status", false).is_none());
        let fixtures = [
            (
                "opend/status",
                "",
                serde_json::json!(["opend_status", []]),
                "{}",
                "{}",
            ),
            (
                "opend/captcha",
                "",
                serde_json::json!(["opend_captcha", []]),
                "{}",
                "{}",
            ),
            (
                "strategies/events",
                "id=first&id=second",
                serde_json::json!(["strategy_events", ["second"]]),
                r#"{"events":[]}"#,
                r#"{"events":[]}"#,
            ),
            (
                "state",
                "",
                serde_json::json!(["state", [nas_market_trading::gateway::owner("fixture")]]),
                r#"{"locked":true}"#,
                r#"{"locked":true}"#,
            ),
            (
                "accounts",
                "",
                serde_json::json!(["accounts", []]),
                r#"[{"acc_id":"100"}]"#,
                r#"{"accounts":[{"acc_id":"100"}]}"#,
            ),
            (
                "journal",
                "env=S&acc_id=a&acc_id=b",
                serde_json::json!(["journal", ["b", "S"]]),
                r#"[{"owner":"private","id":"1","n":1234567890123456789012,"extra":{"owner":"retained"}}]"#,
                r#"{"operations":[{"id":"1","n":1234567890123456789012,"extra":{"owner":"retained"}}]}"#,
            ),
            (
                "options",
                "code=us.spy",
                serde_json::json!(["option_chain", ["US.SPY", ""]]),
                r#"{"expirations":[]}"#,
                r#"{"expirations":[]}"#,
            ),
            (
                "options/size",
                "price=0.25&acc_id=a&env=S&code=us.abc&side=BUY&fraction=1",
                serde_json::json!(["option_size", ["a", "S", "US.ABC", "BUY", "1", 0.25]]),
                r#"{"qty":5}"#,
                r#"{"qty":5}"#,
            ),
        ];
        for (path, query, expected, raw, body) in fixtures {
            let route = format!("/api/trade/{path}");
            let worker = async {
                let (mut conn, _) = listener.accept().await.unwrap();
                let len = conn.read_u32().await.unwrap() as usize;
                let mut bytes = vec![0; len];
                conn.read_exact(&mut bytes).await.unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
                conn.write_u16(200).await.unwrap();
                conn.write_all(raw.as_bytes()).await.unwrap();
            };
            let (res, ()) = tokio::join!(read(&socket, &route, query, "fixture", true), worker);
            let res = res.unwrap();
            assert_eq!(res.headers()["cache-control"], "no-store");
            assert_eq!(
                res.into_body().collect().await.unwrap().to_bytes().as_ref(),
                body.as_bytes()
            );
        }
        // Missing required inputs never reach the broker.
        let res = read(
            &socket,
            "/api/trade/options/nearest",
            "code=x",
            "fixture",
            false,
        )
        .await
        .unwrap();
        assert_eq!(res.status(), 422);
    }
}
