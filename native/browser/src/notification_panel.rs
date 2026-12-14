//! Per-mounted notification profile library, editor and delivery history.
//! Secrets exist only in the password controls and in one outgoing request.
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::RefCell;

type Fields = IndexMap<String, String>;
#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
struct Profile {
    id: String,
    name: String,
    enabled: bool,
    format: String,
    title_field: String,
    body_field: String,
    success_field: String,
    success_value: String,
    extra_fields: Fields,
    daily_limit: f64,
    has_url: bool,
    has_headers: bool,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: true,
            format: "json".into(),
            title_field: "title".into(),
            body_field: "body".into(),
            success_field: String::new(),
            success_value: String::new(),
            extra_fields: Fields::new(),
            daily_limit: 100.,
            has_url: false,
            has_headers: false,
        }
    }
}
#[derive(Deserialize)]
struct Delivery {
    id: String,
    channel_id: String,
    event_id: String,
    status: String,
    created: f64,
    attempts: u32,
    error: String,
}
#[derive(Default, Deserialize)]
struct Library {
    channels: Vec<Profile>,
    records: Vec<Delivery>,
}
#[derive(Default)]
struct Panel {
    secure: bool,
    loaded: bool,
    busy: bool,
    dirty: bool,
    show_records: bool,
    revision: u32,
    current: Profile,
    library: Library,
    notice: String,
    error: String,
}
fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}
fn fields(s: &str, label: &str) -> Result<Fields, String> {
    serde_json::from_str::<&serde_json::value::RawValue>(s)
        .map_err(|_| format!("{label}需要填写 JSON 对象。"))?;
    serde_json::from_str::<Fields>(s).map_err(|_| format!("{label}的键和值都需要是字符串。"))
}
#[derive(Deserialize, Serialize)]
struct Form {
    name: String,
    enabled: bool,
    format: String,
    title_field: String,
    body_field: String,
    success_field: String,
    success_value: String,
    daily_limit: f64,
    url: String,
    headers: String,
    #[serde(default)]
    smtp: Option<Fields>,
    extra_fields: String,
}
#[derive(Serialize)]
struct Save<'a> {
    name: &'a str,
    enabled: bool,
    format: &'a str,
    title_field: &'a str,
    body_field: &'a str,
    success_field: &'a str,
    success_value: &'a str,
    daily_limit: serde_json::Number,
    url: Option<&'a str>,
    headers: Option<Fields>,
    #[serde(skip_serializing_if="Option::is_none")]
    smtp: Option<Fields>,
    extra_fields: Fields,
}
impl Form {
    fn payload(&self) -> Result<String, String> {
        let nonempty = |s: &str| !trim(s).is_empty();
        let payload = Save {
            name: trim(&self.name),
            enabled: self.enabled,
            format: &self.format,
            smtp: self.smtp.clone(),
            title_field: &self.title_field,
            body_field: &self.body_field,
            success_field: &self.success_field,
            success_value: &self.success_value,
            daily_limit: if self.daily_limit.fract() == 0.
                && self.daily_limit.abs() < (1_u64 << 53) as f64
            {
                (self.daily_limit as i64).into()
            } else {
                serde_json::Number::from_f64(self.daily_limit).ok_or("无效的每日请求上限")?
            },
            url: nonempty(&self.url).then(|| trim(&self.url)),
            headers: if nonempty(&self.headers) {
                Some(fields(&self.headers, "请求头")?)
            } else {
                None
            },
            extra_fields: fields(
                if nonempty(&self.extra_fields) {
                    trim(&self.extra_fields)
                } else {
                    "{}"
                },
                "附加字段",
            )?,
        };
        serde_json::to_string(&payload).map_err(|e| e.to_string())
    }
}
#[derive(Serialize)]
struct Request {
    method: &'static str,
    path: String,
    body: Option<String>,
}
impl Request {
    fn new(method: &'static str, path: &str, body: Option<String>) -> Self {
        Self {
            method,
            path: format!("/api/trade/notifications{path}"),
            body,
        }
    }
    fn profiles() -> Self {
        Self::new("GET", "/profiles", None)
    }
}
impl Panel {
    fn select(&mut self, profile: Profile) {
        self.current = profile;
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1);
        self.notice.clear();
        self.error.clear();
    }
    fn error(&mut self, e: String) {
        self.busy = false;
        self.error = e;
    }
    fn step(&mut self, action: &str, body: &[u8]) -> Result<Option<Request>, String> {
        let text = || std::str::from_utf8(body).map_err(|e| e.to_string());
        match action {
            "public" | "secure" => {
                *self = Self {
                    secure: action == "secure",
                    ..Self::default()
                };
                return Ok(self.secure.then(Request::profiles));
            }
            "reload" => {
                self.error.clear();
                return Ok(Some(Request::profiles()));
            }
            "loaded" => {
                self.library = serde_json::from_slice(body).map_err(|e| e.to_string())?;
                self.loaded = true;
                self.select(self.library.channels.first().cloned().unwrap_or_default());
            }
            "select" => {
                let id = text()?;
                if id.is_empty() {
                    self.select(Profile::default())
                } else if let Some(p) = self.library.channels.iter().find(|p| p.id == id).cloned() {
                    self.select(p)
                }
            }
            "edit" | "secret" => {
                self.dirty = true;
                if action == "edit" {
                    self.notice.clear();
                }
            }
            "save" | "test" | "remove" | "refresh" => {
                if !self.loaded || self.busy {
                    return Ok(None);
                }
                self.error.clear();
                self.notice.clear();
                self.busy = true;
                let saved = !self.current.id.is_empty();
                let path = if saved {
                    format!("/channels/{}", self.current.id)
                } else {
                    "/channels".into()
                };
                return Ok(Some(match action {
                    "save" => {
                        let form: Form = serde_json::from_slice(body).map_err(|e| e.to_string())?;
                        Request::new(
                            if saved { "PUT" } else { "POST" },
                            &path,
                            Some(form.payload()?),
                        )
                    }
                    "test" => Request::new("POST", &format!("{path}/test"), Some("{}".into())),
                    "remove" => Request::new("DELETE", &path, None),
                    _ => Request::profiles(),
                }));
            }
            "saved" => {
                let profile: Profile = serde_json::from_slice(body).map_err(|e| e.to_string())?;
                self.library.channels.retain(|p| p.id != profile.id);
                self.library.channels.insert(0, profile.clone());
                self.select(profile);
                self.notice = format!(
                    "已保存「{}」。在监控任务中选择此方案即可使用。",
                    self.current.name
                );
                self.busy = false;
            }
            "removed" => {
                self.library.channels.retain(|p| p.id != self.current.id);
                self.select(self.library.channels.first().cloned().unwrap_or_default());
                self.notice = "方案已删除。".into();
                self.busy = false;
            }
            "tested" => {
                self.notice = "测试消息已排队。请在投递记录中查看回执。".into();
                self.show_records = true;
                return Ok(Some(Request::profiles()));
            }
            "records" => {
                let next: Library = serde_json::from_slice(body).map_err(|e| e.to_string())?;
                self.library.records = next.records;
                self.busy = false;
            }
            "failure" => self.error(text()?.to_owned()),
            "history" => self.show_records = body == b"true",
            _ => return Err("操作失败，请重试".into()),
        }
        Ok(None)
    }
    fn view(&self, request: Option<Request>, catalog: bool) -> Value {
        let mut result = json!({"stage":if !self.secure {"public"}else if !self.loaded{"loading"}else{"editor"},
            "revision":self.revision,"dirty":self.dirty,"busy":self.busy,"notice":self.notice,"error":self.error,
            "history":self.show_records,"saved":!self.current.id.is_empty(),"has_headers":self.current.has_headers,
            "no_profiles":self.library.channels.is_empty(),"request":request});
        if catalog {
            result["draft"] = json!(self.current);
            result["extra"] =
                json!(serde_json::to_string_pretty(&self.current.extra_fields).unwrap_or_default());
            result["choices"] = self
                .library
                .channels
                .iter()
                .map(|p| {
                    json!([
                        p.id,
                        if p.enabled {
                            p.name.clone()
                        } else {
                            format!("{}（已停用）", p.name)
                        }
                    ])
                })
                .collect();
            result["records"]=self.library.records.iter().filter(|r|self.current.id.is_empty()||r.channel_id==self.current.id)
                .map(|r|json!({"id":r.id,"label":match r.status.as_str(){
                    "pending"=>"等待发送","sending"=>"正在发送","accepted"=>"接收端已接收","retry"=>"等待重试",
                    "failed"=>"发送失败","unknown"=>"结果待核对","cancelled"=>"已取消",other=>other},
                    "kind":if r.event_id.starts_with("test:"){"测试消息"}else if r.event_id.starts_with("started:"){"盯盘开始通知"}else{"监控提醒"},
                    "created":r.created,"attempts":r.attempts,"error":r.error})).collect();
        }
        result
    }
}
#[derive(Default)]
struct Runtime {
    panel: Panel,
    buf: Vec<u8>,
    output: Vec<u8>,
}
thread_local! {static STATE:RefCell<Runtime>=RefCell::default();}
#[no_mangle]
pub extern "C" fn notify_panel_input(size: usize) -> *mut u8 {
    STATE.with_borrow_mut(|s| {
        s.buf.resize(size, 0);
        s.buf.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn notify_panel_step(action_bytes: usize) -> *const u8 {
    STATE.with_borrow_mut(|runtime| {
        let Runtime { panel, buf, output } = runtime;
        let (a, b) = buf.split_at(action_bytes);
        let action = std::str::from_utf8(a).unwrap_or("");
        let req = match panel.step(action, b) {
            Ok(r) => r,
            Err(e) => {
                panel.error(e);
                None
            }
        };
        let catalog = matches!(
            action,
            "loaded" | "saved" | "removed" | "select" | "records"
        );
        *output = serde_json::to_vec(&panel.view(req, catalog)).unwrap_or_default();
        // Drop the editor's temporary credentials once the request has been built.
        buf.fill(0);
        output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn notify_panel_len() -> usize {
    STATE.with_borrow(|s| s.output.len())
}
#[no_mangle]
pub extern "C" fn notify_panel_clear() {
    STATE.with_borrow_mut(|s| s.output.fill(0));
}
const TEMPLATE: &str = include_str!("notification_panel.html");
#[no_mangle]
pub extern "C" fn notify_panel_template() -> *const u8 {
    TEMPLATE.as_ptr()
}
#[no_mangle]
pub extern "C" fn notify_panel_template_len() -> usize {
    TEMPLATE.len()
}
