//! Authenticated on-demand analysis. Each listener talks to its own registry.
//! Only malformed or unsupported requests can delegate before an exchange.
use crate::chart_http::{full, response, small_json, Body};
use http_body_util::BodyExt;
use hyper::{
    header::{HeaderValue, CACHE_CONTROL},
    Method, Request, Response, StatusCode,
};
use serde_json::value::RawValue;
use std::{collections::HashMap, path::Path};

fn read_request(req: &Request<Body>, suffix: &str) -> Option<(Vec<u8>, bool)> {
    if suffix == "/fibonacci" {
        let params: HashMap<_, _> =
            form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes()).collect();
        let symbol = params.get("symbol")?;
        let period = params.get("period")?;
        let mode = params.get("mode").map(|m| m.as_ref()).unwrap_or("regular");
        if !nas_market_settings::analysis::PERIODS.contains(&period.as_ref())
            || !matches!(mode, "regular" | "extended" | "all")
        {
            return None;
        }
        return Some((
            serde_json::to_vec(&("fibonacci", (symbol, period, mode))).ok()?,
            false,
        ));
    }
    let id = suffix.strip_prefix("/jobs/")?;
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    Some((serde_json::to_vec(&("poll", [id])).ok()?, true))
}

pub async fn serve(req: &mut Request<Body>, socket: &Path, trade: bool) -> Option<Response<Body>> {
    let base = if trade {
        "/api/trade/market-analysis"
    } else {
        "/api/market-analysis"
    };
    let suffix = req.uri().path().strip_prefix(base)?;
    let submit = req.method() == Method::POST && suffix == "/jobs";
    let (request, polling) = if req.method() == Method::GET {
        read_request(req, suffix)?
    } else if req.method() == Method::POST
        && (submit || trade && suffix.is_empty())
        && small_json(req)
    {
        let owner = if submit && req.headers().contains_key("x-analysis-archive") {
            if req.headers().get_all("x-analysis-archive").iter().count() != 1 {
                return None;
            }
            Some(crate::report_archive::archive_token(req)?.to_owned())
        } else {
            None
        };
        let Ok(body) = std::mem::replace(req.body_mut(), full("")).collect().await else {
            return Some(crate::trade_http::internal_error());
        };
        let bytes = body.to_bytes();
        *req.body_mut() = full(bytes.clone());
        let data: &RawValue = serde_json::from_slice(&bytes).ok()?;
        if !data.get().starts_with('{') {
            return None;
        }
        let frame = if submit {
            serde_json::to_vec(&("submit", (data, owner)))
        } else {
            serde_json::to_vec(&("sync", [data]))
        };
        (frame.ok()?, false)
    } else {
        return None;
    };

    // A lost reply can still mean the job was queued. Never retry via ASGI.
    let mut reply =
        match crate::broker_read::exchange(&socket.with_extension("analysis.sock"), &request).await
        {
            Ok((status, json)) => {
                let status = if submit && status == 200 {
                    StatusCode::ACCEPTED
                } else {
                    StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
                };
                let mut res = response(status, "application/json", json);
                if polling && status == StatusCode::OK {
                    res.headers_mut()
                        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
                }
                res
            }
            Err(_) => crate::trade_http::internal_error(),
        };
    if trade {
        crate::trade_http::secure_headers(&mut reply);
    }
    Some(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn dispatch_is_role_local_and_never_retries_an_uncertain_submission() {
        let dir = tempfile::tempdir().unwrap();
        let token = "a".repeat(64);
        let body = json!({"symbol":"US.AAPL","period":"5m"});
        for (trade, method, suffix, expected, result, status) in [
            (
                false,
                Method::POST,
                "/jobs",
                json!(["submit", [body, token]]),
                200,
                202,
            ),
            (
                false,
                Method::GET,
                "/jobs/key_2-",
                json!(["poll", ["key_2-"]]),
                200,
                200,
            ),
            (
                true,
                Method::GET,
                "/jobs/key_2-",
                json!(["poll", ["key_2-"]]),
                404,
                404,
            ),
            (
                true,
                Method::GET,
                "/fibonacci?period=1d&symbol=US.X",
                json!(["fibonacci", ["US.X", "1d", "regular"]]),
                503,
                503,
            ),
            (true, Method::POST, "", json!(["sync", [body]]), 200, 200),
            (
                true,
                Method::POST,
                "/jobs",
                json!(["submit", [body, token]]),
                429,
                429,
            ),
            (
                false,
                Method::POST,
                "/jobs",
                json!(["submit", [body, token]]),
                0,
                500,
            ),
        ] {
            let (role, prefix) = if trade {
                ("trade", "/api/trade/market-analysis")
            } else {
                ("chart", "/api/market-analysis")
            };
            let socket = dir.path().join(format!("{role}.sock"));
            let path = dir.path().join(format!("{role}.analysis.sock"));
            let server = tokio::net::UnixListener::bind(&path).unwrap();
            let mut req = Request::builder()
                .method(method)
                .uri(format!("{prefix}{suffix}"))
                .header("x-analysis-archive", &token)
                .body(full(body.to_string()))
                .unwrap();
            let worker = async {
                let (mut stream, _) = server.accept().await.unwrap();
                let mut data = vec![0; stream.read_u32().await.unwrap() as usize];
                stream.read_exact(&mut data).await.unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&data).unwrap(), expected);
                if result != 0 {
                    stream.write_u16(result).await.unwrap();
                    stream.write_all(b"{}").await.unwrap();
                }
            };
            let (res, ()) = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                tokio::join!(serve(&mut req, &socket, trade), worker)
            })
            .await
            .unwrap();
            let res = res.unwrap();
            assert_eq!(res.status(), status);
            if trade || suffix == "/jobs/key_2-" {
                assert_eq!(res.headers()[CACHE_CONTROL], "no-store");
            }
            std::fs::remove_file(path).unwrap();
        }
    }

    #[tokio::test]
    async fn invalid_envelopes_keep_the_original_body_for_field_errors() {
        for (suffix, body, token) in [
            ("/jobs", "{", "a".repeat(64)),
            ("/jobs", "{}", "invalid".into()),
            ("", "{}", "a".repeat(64)),
        ] {
            let mut req = Request::post(format!("/api/market-analysis{suffix}"))
                .header("x-analysis-archive", token)
                .body(full(body))
                .unwrap();
            assert!(serve(&mut req, Path::new("unused"), false).await.is_none());
            assert_eq!(req.into_body().collect().await.unwrap().to_bytes(), body);
        }
    }
}
