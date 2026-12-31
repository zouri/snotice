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
pub use snotice_core::desktop::Desktop;
pub fn desktop() -> Desktop {
    #[cfg(target_os = "macos")]
    {
        Desktop::MacOS
    }
    #[cfg(windows)]
    {
        Desktop::Windows
    }
    #[cfg(target_os = "linux")]
    {
        match gpui::guess_compositor() {
            "X11" => Desktop::X11,
            "Wayland" => Desktop::Wayland,
            _ => Desktop::Headless,
        }
    }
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
