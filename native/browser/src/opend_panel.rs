//! Each mounted OpenD panel owns one WASM instance. Submitted credentials stay in the DOM host.
use serde::Serialize;
use serde_json::{json, Value};
use std::cell::RefCell;

#[derive(Default)]
struct Panel {
    secure: bool,
    live: bool,
    stopped: bool,
    expired: bool,
    disabled: bool,
    reading: bool,
    sending: bool,
    epoch: u32,
    status: Value,
    revision: Value,
    last_polled_stage: Value,
    picture: Value,
    read_error: String,
    error: String,
    notice: &'static str,
    input: Vec<u8>,
    output: Vec<u8>,
}
#[derive(Serialize)]
struct Field {
    label: &'static str,
    hint: &'static str,
    button: &'static str,
    kind: &'static str,
    mode: &'static str,
    autocomplete: &'static str,
    limit: u16,
}
fn field(stage: &str) -> Option<Field> {
    let (label, hint, button) = match stage {
        "account" => ("moomoo 账号", "moomoo ID、邮箱，或 +区号 手机号", "下一步"),
        "password" => ("moomoo 登录密码", "输入登录密码，不是交易密码", "登录"),
        "sms" => ("手机验证码", "输入收到的验证码", "验证"),
        "captcha" => ("图形验证码", "输入图片中的字符", "验证"),
        _ => return None,
    };
    Some(Field {
        label,
        hint,
        button,
        kind: if stage == "password" {
            "password"
        } else {
            "text"
        },
        mode: if stage == "sms" { "numeric" } else { "text" },
        autocomplete: if stage == "password" {
            "new-password"
        } else {
            "off"
        },
        limit: if stage == "password" { 256 } else { 128 },
    })
}
impl Panel {
    fn view(&self) -> Value {
        let stage = self.status["stage"].as_str().unwrap_or("");
        let title = match stage {
            "starting" => "OpenD 正在启动",
            "account" => "输入 moomoo 账号",
            "password" => "输入登录密码",
            "waiting" => "正在处理登录",
            "sms" => "验证手机验证码",
            "captcha" => "验证图形验证码",
            "ready" => "OpenD 已登录",
            "error" => "登录未完成",
            "unavailable" => "登录服务未就绪",
            _ if !self.status.is_null() => "OpenD 状态待确认",
            _ if self.read_error.is_empty() => "正在读取状态…",
            _ => "暂时无法读取 OpenD 状态",
        };
        let mode = if self.disabled {
            "disabled"
        } else if !self.secure {
            "public"
        } else if self.expired {
            "expired"
        } else {
            "active"
        };
        json!({"mode":mode,"stage":stage,"title":title,"message":self.status["message"],
            "version":self.status["version"],"retry":self.status["retry_allowed"],"busy":self.sending,
            "error":if self.error.is_empty(){&self.read_error}else{&self.error},
            "notice":self.notice,"picture":self.picture,"field":field(stage)})
    }

    fn event(&mut self, name: &str, arg: &Value) -> Value {
        let mut result = json!({});
        let ticket = arg["ticket"].as_u64();
        let current = self.live && ticket == Some(u64::from(self.epoch));
        match name {
            "mount" => {
                self.live = true;
                self.secure = arg["secure"] == true;
            }
            "unmount" => self.live = false,
            "read" | "refresh" => {
                if name == "refresh" {
                    self.error.clear()
                }
                if self.live && self.secure && !self.stopped && !self.reading && !self.sending {
                    self.reading = true;
                    result["ticket"] = self.epoch.into();
                }
            }
            "read_response" | "picture_response" | "send_response" => {
                if !self.live || (name != "send_response" && !current) {
                    return result;
                }
                if arg["code"] == 401 {
                    self.stopped = true;
                    self.expired = true;
                    self.status = Value::Null;
                    self.picture = Value::Null;
                    self.notice = "";
                    self.error.clear();
                    self.read_error.clear();
                    result = json!({"clear":true,"stop":true});
                } else if name == "read_response" && arg["code"] == 404 {
                    self.stopped = true;
                    self.disabled = true;
                    self.status = Value::Null;
                    self.picture = Value::Null;
                    result = json!({"clear":true,"stop":true});
                } else {
                    result["accept"] = true.into()
                }
            }
            "status" if current => {
                let status = &arg["data"];
                if self.revision != status["revision"] {
                    result["clear"] = true.into();
                    self.revision = status["revision"].clone();
                }
                self.read_error.clear();
                result["ready"] =
                    (status["stage"] == "ready" && self.last_polled_stage != "ready").into();
                self.last_polled_stage = status["stage"].clone();
                if status["stage"] == "captcha" {
                    result["captcha"] = true.into()
                } else {
                    self.picture = Value::Null;
                }
                self.status = status.clone();
            }
            "picture" if current => self.picture = arg["data"]["image"].clone(),
            "read_error" if current => {
                self.read_error = arg["message"].as_str().unwrap_or("").to_owned()
            }
            "read_done" => self.reading = false,
            "send" if self.live && !self.sending && !self.expired && !self.status.is_null() => {
                self.sending = true;
                self.epoch = self.epoch.wrapping_add(1);
                self.error.clear();
                self.notice = "";
                result = json!({"revision":self.status["revision"],"clear":true,"accept":true});
            }
            "sent" if self.live => {
                self.status = arg["data"].clone();
                self.revision = self.status["revision"].clone();
                if arg["action"] == "request_sms" {
                    self.notice = "验证码请求已发送，请等待 OpenD 验证结果。";
                }
            }
            "send_error" if self.live => {
                self.error = arg["message"].as_str().unwrap_or("").to_owned()
            }
            "send_done" => {
                self.sending = false;
                result["refresh"] = self.live.into();
            }
            _ => {}
        }
        result
    }
}
thread_local! {static PANEL:RefCell<Panel>=RefCell::default();}

#[no_mangle]
pub extern "C" fn opend_panel_input(len: usize) -> *mut u8 {
    PANEL.with_borrow_mut(|p| {
        p.input.resize(len, 0);
        p.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn opend_panel_event() -> usize {
    PANEL.with_borrow_mut(|p| {
        let event: Value = serde_json::from_slice(&p.input).unwrap_or_default();
        let effects = p.event(event["name"].as_str().unwrap_or(""), &event);
        p.output =
            serde_json::to_vec(&json!({"view":p.view(),"effects":effects})).unwrap_or_default();
        p.output.len()
    })
}
#[no_mangle]
pub extern "C" fn opend_panel_output() -> *const u8 {
    PANEL.with_borrow(|p| p.output.as_ptr())
}

const SHELL: &str = include_str!("opend_panel.html");
#[no_mangle]
pub extern "C" fn opend_panel_shell() -> *const u8 { SHELL.as_ptr() }
#[no_mangle]
pub extern "C" fn opend_panel_shell_len() -> usize { SHELL.len() }
