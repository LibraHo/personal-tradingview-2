//! Operator-configured HTTP destinations use the same URL components as the V1 gateway.
use std::net::Ipv6Addr;
use unicode_normalization::UnicodeNormalization;

pub const INVALID_GATEWAY: &str = "请填写有效的 OpenClaw 网关地址";
pub const INVALID_TOKEN: &str = "请为此网关填写有效的凭证";
pub const INVALID_WEBHOOK: &str = "请填写有效的 HTTP 或 HTTPS 请求地址；中文参数需 URL 编码";

fn valid_port(port: &str) -> bool {
    let digits = port.trim_start_matches('0');
    port.bytes().all(|c| c.is_ascii_digit()) && (digits.is_empty() || digits.parse::<u16>().is_ok())
}

fn address_literal(host: &str) -> bool {
    if let Some(future) = host.strip_prefix('v') {
        return future.split_once('.').is_some_and(|(version, name)| {
            !version.is_empty()
                && version.bytes().all(|c| c.is_ascii_hexdigit())
                && !name.is_empty()
        });
    }
    let addr = match host.split_once('%') {
        Some((addr, scope)) if !scope.is_empty() && !scope.contains('%') => addr,
        Some(_) => return false,
        None => host,
    };
    addr.parse::<Ipv6Addr>().is_ok()
}

fn authority(text: &str) -> bool {
    if !text.is_ascii()
        && text
            .chars()
            .filter(|c| !matches!(c, '@' | ':' | '#' | '?'))
            .nfkc()
            .any(|c| matches!(c, '/' | '?' | '#' | '@' | ':'))
    {
        return false;
    }
    let hostinfo = match text.rsplit_once('@') {
        // Both the username and password must be empty.
        Some(("" | ":", host)) => host,
        Some(_) => return false,
        None => text,
    };
    if hostinfo.contains(['[', ']']) {
        let Some((host, rest)) = hostinfo.strip_prefix('[').and_then(|v| v.split_once(']')) else {
            return false;
        };
        return address_literal(host)
            && (rest.is_empty() || rest.strip_prefix(':').is_some_and(valid_port));
    }
    let (host, port) = hostinfo.split_once(':').unwrap_or((hostinfo, ""));
    !host.is_empty() && valid_port(port)
}

fn web_url(raw: &str, query_allowed: bool) -> bool {
    let url = raw.trim_start_matches(|c: char| c <= ' ');
    let clean;
    let url = if url.contains(['\r', '\n', '\t']) {
        clean = url.replace(['\r', '\n', '\t'], "");
        &clean
    } else {
        url
    };
    let Some((scheme, tail)) = url.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let (rest, fragment) = tail.split_once('#').unwrap_or((tail, ""));
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    fragment.is_empty()
        && (query_allowed || query.is_empty())
        && authority(rest.split('/').next().unwrap_or(""))
}

pub fn validate_webhook(url: &str) -> Result<(), &'static str> {
    webhook(url).then_some(()).ok_or(INVALID_WEBHOOK)
}

pub fn webhook(url: &str) -> bool {
    url.len() <= 4096 && url.bytes().all(|c| (33..=126).contains(&c)) && web_url(url, true)
}

#[derive(Default)]
pub struct Gateway {
    pub url: String,
    pub token: String,
    pub agent: String,
}
impl Gateway {
    pub fn update(
        self,
        provider: &str,
        url: &str,
        token: &str,
        agent: &str,
    ) -> Result<Self, &'static str> {
        if direct(provider) {
            let fixed = channel(provider).unwrap()["url"].as_str().unwrap();
            let url = url.trim_end_matches('/');
            let endpoint = if fixed.is_empty() { url } else { fixed };
            let agent_gateway = matches!(provider, "hermes" | "agents" | "openai_agents" | "openwebui");
            if (!url.is_empty() && url != endpoint)
                || !web_url(endpoint, false)
                || !(agent_gateway || endpoint.starts_with("https://"))
                || !endpoint.bytes().all(|b| b.is_ascii_graphic())
                || endpoint.contains(['@', '?', '#', '\\'])
                || endpoint.ends_with("/chat/completions")
                || endpoint.ends_with("/messages")
            {
                return Err("请填写有效的接口基础地址，不含请求路径、参数或凭证");
            }
            if !valid_model(agent) {
                return Err("请填写有效的模型 ID");
            }
            let key = if token.trim().is_empty() && self.url == endpoint {
                self.token
            } else {
                token.trim().to_owned()
            };
            if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
                return Err("请填写该服务的 API Key");
            }
            return Ok(Self {
                url: endpoint.into(),
                agent: agent.into(),
                token: key,
            });
        }
        if provider != "openclaw" {
            return Ok(self);
        }
        if agent.len() > 80
            || !agent
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("请检查 OpenClaw Agent ID");
        }
        let target = url.trim_end_matches('/');
        if !web_url(target, false) {
            return Err(INVALID_GATEWAY);
        }
        let supplied =
            token.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c));
        let token = if supplied.is_empty() && self.url == target {
            self.token
        } else {
            supplied.to_owned()
        };
        if token.is_empty() || !token.bytes().all(|c| (33..=126).contains(&c)) {
            return Err(INVALID_TOKEN);
        }
        Ok(Self {
            url: target.to_owned(),
            token,
            agent: agent.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn destinations_and_credentials() {
        for url in [
            "https://[::1]:8443/api",
            "http://@host/#",
            "http://:@host",
            "HTTP://[vA.local]",
            "http://例.test",
        ] {
            assert!(web_url(url, false), "{url}");
        }
        for url in [
            "https://[127.0.0.1]",
            "http://[::1]bad",
            "http://user@test",
            "http://x＠host",
            "http://host:65536",
            "http://host?token",
        ] {
            assert!(!web_url(url, false), "{url}");
        }
        assert!(webhook("HTTP://[fe80::1%25eth0]:00443/?key=test"));
        assert!(!webhook("http://主机"));
    }
}

pub fn channel(provider: &str) -> Option<&'static serde_json::Value> {
    static SERVICES: std::sync::OnceLock<Vec<serde_json::Value>> = std::sync::OnceLock::new();
    SERVICES
        .get_or_init(|| serde_json::from_str(include_str!("ai_channels.json")).unwrap())
        .iter()
        .find(|s| s["id"] == provider)
}
pub fn protocol(provider: &str) -> &'static str {
    channel(provider)
        .and_then(|s| s["protocol"].as_str())
        .unwrap_or("")
}
pub fn direct(provider: &str) -> bool {
    matches!(protocol(provider), "chat" | "messages")
}
pub fn valid_model(model: &str) -> bool {
    (1..=80).contains(&model.len())
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/' | b':'))
}
pub const INIT: &str = "CREATE TABLE IF NOT EXISTS ai_channels(provider TEXT PRIMARY KEY,url TEXT NOT NULL,token TEXT NOT NULL,agent TEXT NOT NULL)";
pub const PRESERVE: &str = "INSERT OR IGNORE INTO ai_channels SELECT 'openclaw',url,token,agent FROM plan_fill_settings WHERE id=1 AND provider IN ('openclaw','server','local') AND url<>''";
pub const PROFILE: &str = "SELECT url,token,agent FROM ai_channels WHERE provider=?";
pub const STORE: &str = "INSERT OR REPLACE INTO ai_channels VALUES(?,?,?,?)";
pub const EXISTS: &str = "SELECT 1 FROM sqlite_master WHERE type='table' AND name='ai_channels'";
pub const CHANNELS: &str = "SELECT provider,url,agent,length(token)>0 FROM ai_channels";
pub fn slot(provider: &str) -> &str {
    if direct(provider) {
        provider
    } else {
        "openclaw"
    }
}
pub const PUBLIC: &str =
    "SELECT provider,url,agent,length(token)>0 AS has_token FROM plan_fill_settings WHERE id=1";
pub const PREVIOUS: &str = "SELECT url,token,agent FROM plan_fill_settings WHERE id=1";
pub const SAVE: &str = "INSERT OR REPLACE INTO plan_fill_settings VALUES(1,?,?,?,?)";
