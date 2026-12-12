//! Fields accepted by the gateway forwarding to the existing OpenD login adapter.
use serde_json::Value;

pub const MAX_BYTES: usize = 4096;
pub const TOO_LARGE: &str = "登录请求过大";
pub const INVALID: &str = "登录字段或格式不正确，请勿输入换行或控制字符";

pub struct Input {
    pub action: String,
    pub revision: String,
    pub value: String,
}

pub fn parse(raw: &[u8]) -> Option<Input> {
    let Value::Object(mut fields) = serde_json::from_slice(raw).ok()? else {
        return None;
    };
    let Value::String(action) = fields.remove("action")? else {
        return None;
    };
    let Value::String(revision) = fields.remove("revision")? else {
        return None;
    };
    let value = match fields.remove("value") {
        None => String::new(),
        Some(Value::String(value)) => value,
        _ => return None,
    };
    if !fields.is_empty()
        || !matches!(
            action.as_str(),
            "account"
                | "password"
                | "sms"
                | "captcha"
                | "request_sms"
                | "request_captcha"
                | "restart"
        )
        || !(16..=64).contains(&revision.len())
        || !revision
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || value.len() > 512
        || value.bytes().any(|b| b < 32 || b == 127)
    {
        return None;
    }
    Some(Input {
        action,
        revision,
        value,
    })
}
