//! Chart POST contracts. Forward nested user inputs unchanged (including integer
//! precision and field order). Noncanonical bodies retain V1 validation errors.
use indexmap::IndexMap;
use serde_json::value::RawValue;

#[derive(Clone, Copy)]
pub enum Command {
    Validate,
    Indicator,
    Strategy,
}

impl Command {
    pub fn parse(path: &str) -> Option<Self> {
        match path {
            "/api/python-indicator/validate" => Some(Self::Validate),
            "/api/python-indicator" => Some(Self::Indicator),
            "/api/strategy/evaluate" => Some(Self::Strategy),
            _ => None,
        }
    }

    pub fn encode(self, bytes: &[u8]) -> Option<Vec<u8>> {
        let body: &RawValue = serde_json::from_slice(bytes).ok()?;
        let fields: IndexMap<String, &RawValue> = serde_json::from_slice(bytes).ok()?;
        let get = |name: &str| fields.get(name).map(|v| v.get());
        let method = match self {
            Self::Strategy => {
                if !get("config")?.starts_with('{')
                    || !matches!(get("lease"), None | Some("true" | "false"))
                {
                    return None;
                }
                "strategy_evaluate"
            }
            Self::Validate | Self::Indicator => {
                if !get("code")?.starts_with('"')
                    || ["symbol", "period", "mode"]
                        .iter()
                        .any(|name| get(name).is_some_and(|s| !s.starts_with('"')))
                    || !matches!(get("adjustment"), None | Some("null" | "\"none\""))
                    || get("inputs").is_some_and(|s| !s.starts_with('{'))
                {
                    return None;
                }
                if matches!(self, Self::Validate) {
                    "validate_python_indicator"
                } else {
                    "python_indicator"
                }
            }
        };
        serde_json::to_vec(&(method, [body])).ok()
    }
}
