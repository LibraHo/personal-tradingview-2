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
