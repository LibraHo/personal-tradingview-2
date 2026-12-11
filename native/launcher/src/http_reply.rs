pub struct Reply {
    pub code: u16,
    pub json: String,
}

impl Reply {
    pub fn detail(code: u16, message: &str) -> Self {
        Self {
            code,
            json: serde_json::json!({"detail":message}).to_string(),
        }
    }
}

pub fn boolean(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "false" | "0" | "off" | "f" | "n" | "no" => Some(false),
        "true" | "1" | "on" | "t" | "y" | "yes" => Some(true),
        _ => None,
    }
}
