#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum MediaKind {
    Sounds,
    Animations,
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;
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
pub fn supports_shortcuts() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::x11()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}
pub fn effect_ids() -> &'static [usize] {
    #[cfg(target_os = "linux")]
    if !linux::x11() {
        return &[0, 4];
    }
    &[0, 1, 2, 3, 4, 5]
}
pub const CUSTOM_MOVIES: bool = cfg!(target_os = "macos");
pub fn supports_payload(payload: &serde_json::Value) -> bool {
    let ids = effect_ids();
    let effect = match payload["category"].as_str() {
        Some("") => 0,
        Some("flash_edge") => 1,
        Some("flash_full") => 2,
        Some("barrage") => 3,
        Some("sound") => 4,
        Some("animation") if !CUSTOM_MOVIES => {
            return ids.contains(&5)
                && payload["animation"]
                    .as_str()
                    .and_then(crate::effects::movie::builtin)
                    .is_some();
        }
        Some("animation") => 5,
        _ => return false,
    };
    ids.contains(&effect)
}
#[cfg(unix)]
pub fn request_example(address: &str, body: &str) -> String {
    let quote = |s: &str| s.replace('\'', r"'\''");
    format!(
        "curl '{}' -H 'Content-Type: application/json' -d '{}'",
        quote(address),
        quote(body)
    )
}
