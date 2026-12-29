//! Synchronous settings requests from the child-only, bundled WebKit document.
use crate::{panel, prefs};
use gpui::{Context, IntoElement, Render, Window, div};
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char};

pub struct Settings;
impl Render for Settings {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // The child window hosts the bundled WKWebView.
        div()
    }
}

type Request = extern "C" fn(*const c_char) -> *mut c_char;
type Release = extern "C" fn(*mut c_char);
unsafe extern "C" {
    fn workspace_open(bytes: *const u8, len: usize, page: i32, request: Request, release: Release);
    fn workspace_refresh();
    fn panel_appearance(mode: i32);
}

fn appearance() {
    let mode = match prefs::current()["appearance"].as_str() {
        Some("light") => 1,
        Some("dark") => 2,
        _ => 0,
    };
    unsafe { panel_appearance(mode) };
}

pub fn open(index: i32) {
    appearance();
    let page = include_str!("workspace/index.html")
        .replace("<!--__LOGO__-->", include_str!("../assets/icon.svg"))
        .replace("/*__STYLE__*/", include_str!("workspace/style.css"))
        .replace(
            "/*__APP__*/",
            concat!(
                include_str!("workspace/icons.js"),
                "\n",
                include_str!("workspace/app.js")
            ),
        );
    unsafe { workspace_open(page.as_ptr(), page.len(), index, request, release) }
}
pub fn refresh() {
    unsafe { workspace_refresh() }
}

extern "C" fn request(raw: *const c_char) -> *mut c_char {
    let bytes = unsafe { CStr::from_ptr(raw) }.to_bytes();
    let result = serde_json::from_slice(bytes)
        .map_err(|e| e.to_string())
        .and_then(handle);
    let response = match result {
        Ok(value) => json!({"value":value}),
        Err(e) => json!({"error":e}),
    };
    CString::new(response.to_string()).unwrap().into_raw()
}
extern "C" fn release(raw: *mut c_char) {
    unsafe { drop(CString::from_raw(raw)) }
}
fn handle(message: Value) -> Result<Value, String> {
    match message[0].as_str() {
        Some("config") => Ok(prefs::current()),
        Some("network") => prefs::update_network(
            message[1].as_str().unwrap_or(""),
            message[2].as_str().unwrap_or(""),
        ),
        Some("login") => {
            let on = message[1].as_bool().ok_or("无效登录项设置")?;
            let state = unsafe { prefs::login_item(i32::from(on)) };
            prefs::login_status(state);
            if state == 2 {
                return Err("请在系统设置中批准登录项".into());
            }
            if state < 0 || state == 3 {
                return Err("请将应用移至应用程序目录后重试".into());
            }
            Ok(json!(state == 1))
        }
        Some("save") => {
            let key = message[1].as_str().ok_or("缺少设置名称")?;
            if !panel::can_save(key) {
                return Err("不支持的设置".into());
            }
            prefs::set(key, message[2].clone())?;
            if key == "appearance" {
                appearance();
            }
            Ok(Value::Null)
        }
        Some(
            "logs" | "triggers" | "test" | "test-result" | "sample" | "preview-tone"
            | "tone-position" | "stop" | "quit",
        ) => panel::ask(message),
        _ => Err("无效请求".into()),
    }
}
