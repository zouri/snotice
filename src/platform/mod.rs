#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum MediaKind {
    Sounds,
    Animations,
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

pub fn tray_state(tag: i32) -> i32 {
    let c = crate::prefs::current();
    match tag {
        14 => i32::from(c["showNotifications"] == true),
        15 => i32::from(c["showSound"] == true),
        _ => 0,
    }
}
pub type FrameDecoder = fn(&str, std::sync::Weak<str>, bool) -> Option<(Vec<image::Frame>, f64)>;
pub fn supports_payload(payload: &serde_json::Value) -> bool {
    let effect = match payload["category"].as_str() {
        Some("") => 0,
        Some("flash_edge") => 1,
        Some("flash_full") => 2,
        Some("barrage") => 3,
        Some("sound") => 4,
        Some("animation") => 5,
        _ => return false,
    };
    EFFECT_IDS.contains(&effect)
}
