use serde_json::Value;
use snotice_core::Shortcut;

mod media;
pub use media::*;

mod appearance;
mod hotkeys;
mod resident;
mod tray;
pub use appearance::*;
pub use hotkeys::set_hotkey;
pub use resident::{post_command, run_resident};
pub use tray::*;
pub fn shortcut_tag(shortcut: Shortcut) -> Option<i32> {
    let [ctrl, alt, shift, meta] = shortcut.modifiers;
    let flags = i32::from(ctrl) * 4096
        + i32::from(alt) * 2048
        + i32::from(shift) * 512
        + i32::from(meta) * 256;
    // kVK_ANSI_A ... kVK_ANSI_Z, then kVK_ANSI_0 ... kVK_ANSI_9.
    const CODES: [i32; 36] = [
        0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16,
        6, 29, 18, 19, 20, 21, 23, 22, 26, 28, 25,
    ];
    Some(flags | CODES["ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".find(shortcut.key)?])
}

pub fn configure_multicast(socket: &socket2::Socket) -> std::io::Result<()> {
    socket.set_reuse_address(true)?;
    socket.set_reuse_port(true)
}

mod native {
    unsafe extern "C" {
        pub fn setup_notifications();
        pub fn source_active(host: *const std::ffi::c_char) -> i32;
        pub fn login_item(change: i32) -> i32;
        pub fn stop_effects();

    }
}

const HOSTS: &[(&str, &str)] = &[
    ("Codex", "com.openai.codex"),
    ("Apple_Terminal", "com.apple.terminal"),
    ("iTerm.app", "com.googlecode.iterm2"),
    ("ghostty", "com.mitchellh.ghostty"),
    ("WezTerm", "com.github.wez.wezterm"),
    ("vscode", "com.microsoft.vscode"),
];

pub fn codex_host() -> &'static str {
    let term = std::env::var("TERM_PROGRAM").unwrap_or_default();
    HOSTS
        .iter()
        .find(|(name, _)| *name == term)
        .unwrap_or(&HOSTS[0])
        .1
}

pub async fn source_frontmost(host: &str) -> bool {
    if !HOSTS.iter().any(|(_, bundle)| *bundle == host) {
        return false;
    }
    let Ok(host) = std::ffi::CString::new(host) else {
        return false;
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    dispatch2::DispatchQueue::main().exec_async(move || {
        let _ = tx.send(unsafe { native::source_active(host.as_ptr()) } != 0);
    });
    tokio::time::timeout(std::time::Duration::from_millis(150), rx)
        .await
        .is_ok_and(|v| v == Ok(true))
}

pub const SHOW_ON_CREATE: bool = false;
pub const NATIVE_APPEARANCE: Option<fn(i32)> = Some(panel_appearance);
pub fn login_item(change: i32) -> i32 {
    unsafe { native::login_item(change) }
}
pub fn stop_effects() {
    crate::media::stop_all();
    unsafe { native::stop_effects() }
}
use std::time::Duration;
use tokio::sync::oneshot;
type Reply = oneshot::Sender<i32>;
unsafe extern "C" {
    fn deliver(data: *const u8, len: usize, context: usize, callback: extern "C" fn(usize, i32));
}
extern "C" fn completed(context: usize, status: i32) {
    // Swift calls this exactly once, even when permission was denied or the receiver timed out.
    let reply = unsafe { Box::from_raw(context as *mut Reply) };
    let _ = reply.send(status);
}

pub async fn send(payload: Value) -> i32 {
    let bytes = payload.to_string();
    let (tx, rx) = oneshot::channel::<i32>();
    // deliver copies the buffer synchronously and dispatches AppKit work to the main queue.
    unsafe {
        deliver(
            bytes.as_ptr(),
            bytes.len(),
            Box::into_raw(Box::new(tx)) as usize,
            completed,
        )
    }
    match tokio::time::timeout(Duration::from_secs(45), rx).await {
        Ok(Ok(code)) => code,
        _ => 500,
    }
}
pub const MONOSPACE: &str = "Menlo";
pub const COPY_REQUEST: &str = "复制 cURL";
