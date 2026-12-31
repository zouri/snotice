use serde_json::Value;
use snotice_core::Shortcut;
use std::ffi::CString;
mod media;
pub use media::*;

#[unsafe(no_mangle)]
pub extern "C" fn command(tag: i32) {
    crate::command(tag);
}
#[unsafe(no_mangle)]
pub extern "C" fn tray_state(tag: i32) -> i32 {
    let c = crate::prefs::current();
    match tag {
        14 => i32::from(c["showNotifications"] == true),
        15 => i32::from(c["showSound"] == true),
        _ => 0,
    }
}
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
        pub fn install();
        pub fn refresh_tray();
        pub fn panel_appearance(mode: i32);
        pub fn snotice_reduce_motion() -> i32;
        pub fn login_item(change: i32) -> i32;
        pub fn set_hotkey(tag: i32, enable: bool) -> bool;
        pub fn stop_effects();
        pub fn preview_custom_tone(
            file: *const std::ffi::c_char,
            volume: f64,
            start: f64,
            end: f64,
        ) -> f64;
        pub fn tone_position(seconds: f64) -> f64;
    }
}

// Tray and window operations are invoked from GPUI's main thread.
pub fn install() {
    unsafe { native::install() }
}
pub fn refresh_tray() {
    unsafe { native::refresh_tray() }
}
pub fn panel_appearance(mode: i32) {
    unsafe { native::panel_appearance(mode) }
}
pub fn reduce_motion() -> bool {
    unsafe { native::snotice_reduce_motion() != 0 }
}
pub fn login_item(change: i32) -> i32 {
    unsafe { native::login_item(change) }
}
pub fn set_hotkey(tag: i32, enable: bool) -> bool {
    unsafe { native::set_hotkey(tag, enable) }
}
pub fn stop_effects() {
    unsafe { native::stop_effects() }
}
pub fn stop_tone() {
    unsafe {
        native::preview_custom_tone(std::ptr::null(), 0., -1., -1.);
    }
}
pub fn preview_tone(file: &str, volume: f64, start: f64, end: f64) -> f64 {
    let Ok(file) = CString::new(file) else {
        return -1.;
    };
    unsafe { native::preview_custom_tone(file.as_ptr(), volume, start, end) }
}
pub fn tone_position(seconds: f64) -> f64 {
    unsafe { native::tone_position(seconds) }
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
