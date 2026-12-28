use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

struct Pipe {
    process: Child,
    reader: BufReader<ChildStdout>,
    last: Instant,
}
impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
impl Pipe {
    fn open() -> Option<Self> {
        let mut p = Command::new("python3")
            .args(["-B", "-u", "-m", "app.news_reader"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let reader = BufReader::new(p.stdout.take()?);
        let pipe = Self {
            reader,
            process: p,
            last: Instant::now(),
        };
        Some(pipe)
    }
    fn query(&mut self, req: &Value) -> Option<Value> {
        let input = self.process.stdin.as_mut()?;
        writeln!(input, "{}", req).ok()?;
        input.flush().ok()?;
        for _ in 0..60 {
            let mut line = String::new();
            if self.reader.read_line(&mut line).ok()? == 0 {
                return None;
            }
            if let Ok(r) = serde_json::from_str::<Value>(&line) {
                if r["kind"].is_string() {
                    self.last = Instant::now();
                    return Some(r);
                }
            }
        }
        None
    }
}
#[derive(Default)]
pub struct Bridge(Option<Pipe>);
impl Bridge {
    pub fn close(&mut self) {
        self.0 = None
    }
    pub fn call(&mut self, request: &Value) -> Result<Value, &'static str> {
        if self
            .0
            .as_ref()
            .is_none_or(|p| p.last.elapsed() > Duration::from_secs(300))
        {
            self.0 = Pipe::open();
        }
        let response = self.0.as_mut().and_then(|p| p.query(request));
        let Some(data) = response else {
            self.close();
            return Err("disconnected");
        };
        if data["kind"] == "error" {
            match data["message"].as_str() {
                Some("stale_plan") => return Err("stale_plan"),
                Some("invalid_model_output") => return Err("invalid_model_output"),
                Some("no_logic") => return Err("no_logic"),
                Some("channel_changed") => return Err("channel_changed"),
                _ => {}
            }
            if data["message"] == "rate_limit" {
                return Err("rate_limit");
            }
            self.close();
            return Err("sdk_failure");
        }
        let valid = match request["type"].as_str().unwrap_or_default() {
            "ANALYZE" => {
                data["kind"] == "analysis" && data["agent"] == "invest" && data["items"].is_array()
            }
            "META" => {
                data["kind"] == "meta"
                    && data["plans"].is_array()
                    && data["groups"].is_array()
                    && data["names"].is_object()
            }
            "QUOTE" => data["kind"] == "quotes" && data["rows"][0]["code"] == request["symbol"],
            "SNAPSHOT" => data["kind"] == "quotes" && data["rows"].is_array(),
            "CALENDAR" => {
                data["kind"] == "calendar"
                    && data["rows"].is_array()
                    && data["begin"] == request["start"]
            }
            _ => {
                data["kind"] == "news"
                    && data["type"] == request["type"]
                    && data["symbol"] == request["symbol"]
                    && data["rows"].is_array()
            }
        };
        if !valid
            || data["at"]
                .as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .is_none()
        {
            self.close();
            return Err("invalid_response");
        }
        Ok(data)
    }
}
