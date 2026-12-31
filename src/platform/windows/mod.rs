mod overlay;
pub use overlay::{cursor_display, hide_overlay, show_overlay};
mod audio;
mod tray;
pub use crate::media::stop_all as stop_effects;
pub use audio::{DEFAULT_TONE, native_media, pick, reveal, system_sounds};
use snotice_core::Shortcut;
pub use tray::{install, refresh_tray, send, set_hotkey};
use windows_registry::CURRENT_USER;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

pub const SHOW_ON_CREATE: bool = true;
pub(crate) use crate::effects::movie::preview as decode_frames;
pub const NATIVE_APPEARANCE: Option<fn(i32)> = None;

pub fn screen_aspect(cursor: bool) -> f32 {
    use windows_sys::Win32::{
        Foundation::POINT, Graphics::Gdi::*, UI::WindowsAndMessaging::GetCursorPos,
    };
    unsafe {
        let mut point = POINT::default();
        if cursor {
            GetCursorPos(&mut point);
        }
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return 16. / 9.;
        }
        let r = info.rcWork;
        (r.right - r.left) as f32 / (r.bottom - r.top).max(1) as f32
    }
}

pub fn shortcut_tag(shortcut: Shortcut) -> Option<i32> {
    let [ctrl, alt, shift, meta] = shortcut.modifiers;
    let modifiers =
        i32::from(alt) + 2 * i32::from(ctrl) + 4 * i32::from(shift) + 8 * i32::from(meta);
    Some((modifiers << 8) | shortcut.key as i32)
}

pub fn login_item(change: i32) -> i32 {
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let Ok(path) = std::env::current_exe() else {
        return -1;
    };
    let Some(path) = path.to_str() else { return -1 };
    let command = format!("\"{path}\"");
    match change {
        -1 => i32::from(
            CURRENT_USER
                .open(RUN)
                .and_then(|k| k.get_string("SNotice"))
                .is_ok_and(|v| v == command),
        ),
        1 if command.encode_utf16().count() <= 260 => CURRENT_USER
            .create(RUN)
            .and_then(|k| k.set_string("SNotice", command))
            .map_or(-1, |_| 1),
        0 => CURRENT_USER
            .options()
            .write()
            .open(RUN)
            .and_then(|k| k.remove_value("SNotice"))
            .map_or(-1, |_| 0),
        _ => -1,
    }
}

pub fn reduce_motion() -> bool {
    let mut enabled = 1i32;
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) != 0
            && enabled == 0
    }
}

pub fn configure_multicast(socket: &socket2::Socket) -> std::io::Result<()> {
    socket.set_reuse_address(true)
}

#[test]
fn windows_shortcut_uses_virtual_key_and_modifiers() {
    assert_eq!(shortcut_tag(Shortcut::parse("⌃⌥N").unwrap()), Some(0x34e));
    assert_eq!(shortcut_tag(Shortcut::parse("⇧⌘0").unwrap()), Some(0xc30));
}
pub const DEFAULT_SHORTCUT: &str = "⌃⌥N";
pub fn shortcut_label(key: &str) -> String {
    key.replace('⌃', "Ctrl+")
        .replace('⌥', "Alt+")
        .replace('⇧', "Shift+")
        .replace('⌘', "Win+")
}
pub const MONOSPACE: &str = "Consolas";
pub const COPY_REQUEST: &str = "复制 PowerShell";
pub fn request_example(address: &str, body: &str) -> String {
    let quote = |s: &str| s.replace('\'', "''");
    format!(
        "Invoke-RestMethod -Method Post -Uri '{}' -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes('{}'))",
        quote(address),
        quote(body)
    )
}

#[test]
fn unsupported_effects_do_not_partially_deliver() {
    use serde_json::json;
    let rule = json!({"name":"test","enabled":true,"fields":[],"fx":[0,5],"body":"hello","cfg":{"animation":"custom:missing.mov"}});
    let config = crate::notification::config(0);
    let pending = tokio::sync::Semaphore::new(1);
    let result = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(crate::hooks::fire(&rule, &json!({}), &config, &pending));
    assert_eq!(result.0, 501);
    assert_eq!(pending.available_permits(), 1);
}
