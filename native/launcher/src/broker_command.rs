//! Operator commands arrive only after TLS session, origin, length and CSRF checks.
//! Preserve raw preview and preset objects, including integer precision and field order.
use crate::{
    broker_read::exchange,
    chart_http::{full, response, small_json, Body},
    trade_http::{internal_error, secure_error, secure_headers},
};
use http_body_util::BodyExt;
use hyper::{Method, Request, Response, StatusCode};
use indexmap::IndexMap;
use nas_market_trading::login_input;
use serde_json::value::RawValue;
use std::path::Path;

pub enum Command {
    Login,
    Lock,
    Unlock,
    Preview,
    Commit,
    Reconcile,
    Acknowledge,
    Resume,
    Presets,
    Strategy(&'static str),
}
enum Parsed {
    Call(&'static str, Vec<Box<RawValue>>),
    Reject(u16, &'static str),
    Delegate,
}
type Fields = IndexMap<String, Box<RawValue>>;
fn string(value: &str) -> Box<RawValue> {
    serde_json::value::to_raw_value(value).expect("JSON string")
}
fn field(fields: &Fields, key: &str) -> Option<String> {
    serde_json::from_str(fields.get(key)?.get()).ok()
}

impl Command {
    pub fn route(method: &Method, path: &str) -> Option<Self> {
        match (method, path.strip_prefix("/api/trade/")?) {
            (&Method::POST, "strategies/save") => Some(Self::Strategy("strategy_save")),
            (&Method::POST, "strategies/test") => Some(Self::Strategy("strategy_test")),
            (&Method::POST, "strategies/start") => Some(Self::Strategy("strategy_start")),
            (&Method::POST, "strategies/delete") => Some(Self::Strategy("strategy_delete")),
            (&Method::POST, "strategies/arm") => Some(Self::Strategy("strategy_arm")),
            (&Method::POST, "strategies/disarm") => Some(Self::Strategy("strategy_disarm")),
            (&Method::POST, "opend/input") => Some(Self::Login),
            (&Method::POST, "lock") => Some(Self::Lock),
            (&Method::POST, "unlock") => Some(Self::Unlock),
            (&Method::POST, "preview") => Some(Self::Preview),
            (&Method::POST, "commit") => Some(Self::Commit),
            (&Method::POST, "reconcile") => Some(Self::Reconcile),
            (&Method::POST, "acknowledge") => Some(Self::Acknowledge),
            (&Method::POST, "protection/resume") => Some(Self::Resume),
            (&Method::PUT, "presets") => Some(Self::Presets),
            _ => None,
        }
    }

    fn parse(&self, body: &[u8], source: &str, owner: &str) -> Parsed {
        use Parsed::*;
        let invalid = || Reject(422, "请求字段或格式不正确");
        if matches!(self, Self::Login) {
            // Preserve the bytes for the worker's shared login model. No
            // request field selects a worker method or a broker operation.
            return match std::str::from_utf8(body) {
                Ok(data) => Call("opend_input", vec![string(data)]),
                Err(_) => Reject(422, login_input::INVALID),
            };
        }
        if matches!(self, Self::Lock) {
            return Call("lock", vec![]);
        }
        let Ok(fields) = serde_json::from_slice::<Fields>(body) else {
            return Delegate;
        };
        let with_default = |key: &str| fields.get(key).cloned().unwrap_or_else(|| string(""));
        match self {
            Self::Login | Self::Lock => unreachable!(),
            Self::Strategy(method) => {
                let raw = serde_json::value::to_raw_value(&fields).expect("strategy object");
                let mut args = vec![raw];
                if *method == "strategy_arm" {
                    args.push(string(owner));
                }
                Call(method, args)
            }
            Self::Preview | Self::Presets => {
                let raw = serde_json::value::to_raw_value(&fields).expect("preserve broker object");
                if matches!(self, Self::Presets) {
                    Call("preferences", vec![raw])
                } else {
                    Call("preview", vec![string(owner), raw])
                }
            }
            Self::Unlock => {
                let (Some(id), Some(password), Some(confirm)) = (
                    field(&fields, "acc_id"),
                    field(&fields, "password"),
                    field(&fields, "confirm"),
                ) else {
                    return invalid();
                };
                if let Err((code, detail)) =
                    nas_market_trading::gateway::validate_unlock(source, &id, &confirm)
                {
                    return Reject(code, detail);
                }
                Call(
                    "unlock",
                    vec![string(owner), string(&id), string(&password)],
                )
            }
            Self::Commit => {
                let (Some(preview), Some(id)) =
                    (field(&fields, "preview_id"), field(&fields, "operation_id"))
                else {
                    return invalid();
                };
                if preview.chars().count() > 128
                    || !(32..=36).contains(&id.len())
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
                {
                    return invalid();
                }
                Call("commit", vec![string(owner), string(&preview), string(&id)])
            }
            Self::Resume => Call("resume_protection", vec![string(owner), with_default("id")]),
            Self::Reconcile => Call("reconcile", vec![with_default("operation_id")]),
            Self::Acknowledge => Call(
                "acknowledge_unknown",
                vec![with_default("operation_id"), with_default("confirmation")],
            ),
        }
    }

    pub async fn serve(
        &self,
        req: &mut Request<Body>,
        socket: &Path,
        source: &str,
        owner: &str,
    ) -> Option<Response<Body>> {
        let bytes = if matches!(self, Self::Lock) {
            bytes::Bytes::new()
        } else if matches!(self, Self::Login) {
            if source != "opend" {
                return None;
            }
            // Bound chunked bodies as well as those with a declared length.
            let limit = http_body_util::Limited::new(
                std::mem::replace(req.body_mut(), full("")),
                login_input::MAX_BYTES,
            );
            match limit.collect().await {
                Ok(body) => body.to_bytes(),
                Err(e) if e.is::<http_body_util::LengthLimitError>() => {
                    return Some(secure_error(413, login_input::TOO_LARGE))
                }
                Err(_) => return Some(secure_error(422, login_input::INVALID)),
            }
        } else {
            if !small_json(req) {
                return None;
            }
            let original = std::mem::replace(req.body_mut(), full(""));
            let Ok(body) = original.collect().await else {
                return Some(secure_error(422, "请求字段或格式不正确"));
            };
            let bytes = body.to_bytes();
            *req.body_mut() = full(bytes.clone());
            bytes
        };
        match self.parse(&bytes, source, owner) {
            Parsed::Reject(status, detail) => Some(secure_error(status, detail)),
            Parsed::Delegate => None,
            Parsed::Call(method, args) => {
                let encoded = serde_json::to_vec(&(method, args)).expect("broker command");
                // Once sent, never replay on another transport, including on worker failure.
                let Ok((status, data)) =
                    exchange(&socket.with_file_name("broker-command.sock"), &encoded).await
                else {
                    return Some(internal_error());
                };
                let Ok(status) = StatusCode::from_u16(status) else {
                    return Some(internal_error());
                };
                let mut res = response(status, "application/json", data);
                secure_headers(&mut res);
                Some(res)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    #[tokio::test]
    async fn login_is_provider_specific_and_bounds_raw_input() {
        let route = Command::route(&Method::POST, "/api/trade/opend/input").unwrap();
        let socket = Path::new("unused");
        let mut req = Request::new(full(vec![b'x'; 4097]));
        assert!(route
            .serve(&mut req, socket, "fixture", "owner")
            .await
            .is_none());
        let res = route
            .serve(&mut req, socket, "opend", "owner")
            .await
            .unwrap();
        assert_eq!(res.status(), 413);
        let mut req = Request::new(full(vec![255]));
        let res = route
            .serve(&mut req, socket, "opend", "owner")
            .await
            .unwrap();
        assert_eq!(res.status(), 422);
        let raw = r#"{"action":"request_sms","revision":"1234567890123456"}"#;
        let Parsed::Call("opend_input", fields) = route.parse(raw.as_bytes(), "opend", "owner")
        else {
            panic!()
        };
        assert_eq!(
            serde_json::from_str::<String>(fields[0].get()).unwrap(),
            raw
        );
    }

    #[test]
    fn strategy_arm_uses_the_session_owner() {
        let route = "/api/trade/strategies/arm";
        assert!(Command::route(&Method::GET, route).is_none());
        let command = Command::route(&Method::POST, route).unwrap();
        let body = br#"{"owner":"supplied","acc_id":123456789123456789123}"#;
        let Parsed::Call("strategy_arm", args) = command.parse(body, "fixture", "authenticated")
        else {
            panic!("expected arm command");
        };
        assert_eq!(args.len(), 2);
        assert_eq!(args[0].get().as_bytes(), body);
        assert_eq!(args[1].get(), r#""authenticated""#);
    }

    #[test]
    fn unlock_checks_provider_and_requires_explicit_confirmation() {
        let parse = |source: &str, id: &str, confirm: &str| {
            let input = serde_json::json!({"acc_id":id,"password":"fixture","confirm":confirm});
            Command::Unlock.parse(input.to_string().as_bytes(), source, "owner")
        };
        assert!(matches!(parse("opend", "1", ""), Parsed::Reject(400, _)));
        assert!(matches!(
            parse("opend", &"1".repeat(26), "UNLOCK REAL"),
            Parsed::Reject(422, _)
        ));
        assert!(matches!(
            parse("opend", &"1".repeat(25), "UNLOCK REAL"),
            Parsed::Call("unlock", _)
        ));
        assert!(matches!(
            parse("fixture", "user:1", "UNLOCK REAL"),
            Parsed::Call("unlock", _)
        ));
    }

    #[tokio::test]
    async fn rejected_input_and_lost_reply_do_not_reissue_a_command() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("http.sock");
        let make = |json: &str| {
            Request::builder()
                .method(Method::POST)
                .header("content-type", "application/json")
                .body(full(json.to_owned()))
                .unwrap()
        };
        let mut bad = make(r#"{"acc_id":"abc","password":"fixture","confirm":"UNLOCK REAL"}"#);
        let res = Command::Unlock
            .serve(&mut bad, &socket, "opend", "assigned-owner")
            .await
            .unwrap();
        assert_eq!(res.status(), 422);
        assert_eq!(
            res.into_body().collect().await.unwrap().to_bytes().as_ref(),
            r#"{"detail":"OpenD 账号格式无效"}"#.as_bytes()
        );

        let server =
            tokio::net::UnixListener::bind(dir.path().join("broker-command.sock")).unwrap();
        let mut req = make(
            r#"{"preview_id":"p","operation_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","owner":"supplied-owner"}"#,
        );
        let lost_reply = async {
            let (mut conn, _) = server.accept().await.unwrap();
            let len = conn.read_u32().await.unwrap() as usize;
            let mut data = vec![0; len];
            conn.read_exact(&mut data).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&data).unwrap(),
                serde_json::json!([
                    "commit",
                    ["assigned-owner", "p", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"]
                ])
            );
            // Dropping without sending a reply simulates interruption after delivery.
        };
        let (res, ()) = tokio::join!(
            Command::Commit.serve(&mut req, &socket, "fixture", "assigned-owner"),
            lost_reply
        );
        assert_eq!(res.unwrap().status(), 500);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(30), server.accept())
                .await
                .is_err()
        );
    }
}
