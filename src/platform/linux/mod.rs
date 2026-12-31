mod autostart;
mod tray;
mod x11;
use super::MediaKind;
pub(crate) use crate::effects::movie::preview as decode_frames;
pub use crate::media::stop_all as stop_effects;
pub use autostart::login_item;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Command,
};
pub use tray::{install, refresh_tray};
pub use x11::{
    cursor_display, hide_overlay, screen_aspect, set_hotkey, shortcut_tag, show_overlay,
};

pub const SHOW_ON_CREATE: bool = true;
pub const NATIVE_APPEARANCE: Option<fn(i32)> = None;
pub const MONOSPACE: &str = "DejaVu Sans Mono";
pub const COPY_REQUEST: &str = "复制 cURL";

pub fn x11() -> bool {
    super::desktop() == super::Desktop::X11
}
pub fn configure_multicast(socket: &socket2::Socket) -> std::io::Result<()> {
    socket.set_reuse_address(true)
}
pub fn reduce_motion() -> bool {
    std::env::var_os("SNOTICE_REDUCE_MOTION").is_some_and(|v| v == "1")
}
// HTTP and MQTT workers can each retire their runtime between notifications.
async fn notification_bus() -> zbus::Result<zbus::Connection> {
    zbus::Connection::session().await
}

#[test]
#[ignore = "requires dbus-run-session"]
fn isolated_notification_bus_survives_runtime_change() {
    let connect = || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let bus = notification_bus().await.unwrap();
            let proxy = zbus::fdo::DBusProxy::new(&bus).await.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(3), proxy.get_id())
                .await
                .unwrap()
                .unwrap();
            bus.unique_name().unwrap().to_string()
        })
    };
    assert_ne!(connect(), connect());
}

pub async fn send(payload: Value) -> i32 {
    if payload["category"] != "" {
        return 501;
    }
    use zbus::zvariant::Value as Variant;
    let notify = async {
        let bus = notification_bus().await?;
        let title = payload["title"].as_str().unwrap_or("SNotice");
        let body = payload["message"]
            .as_str()
            .unwrap_or_default()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let hints = std::collections::HashMap::from([(
            "suppress-sound",
            Variant::Bool(payload["showSound"] != true),
        )]);
        let actions: Vec<&str> = Vec::new();
        let reply = bus
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &(
                    "SNotice",
                    0_u32,
                    "dialog-information",
                    title,
                    body,
                    actions,
                    hints,
                    -1_i32,
                ),
            )
            .await?;
        reply.body().deserialize::<u32>()
    };
    match tokio::time::timeout(std::time::Duration::from_secs(5), notify).await {
        Ok(Ok(_)) => 200,
        _ => 503,
    }
}
pub fn system_sounds() -> Result<PathBuf, String> {
    Ok("/usr/share/sounds/freedesktop/stereo".into())
}
pub fn reveal(path: &Path) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(path.parent().ok_or("无效的路径")?)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
pub fn pick(
    kind: MediaKind,
    _replacement: Option<&str>,
) -> async_channel::Receiver<(bool, String)> {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        if kind != MediaKind::Sounds {
            return;
        }
        let result = match Command::new("zenity")
            .args([
                "--file-selection",
                "--title=导入音频",
                "--file-filter=音频 | *.wav *.wave *.aiff *.aif *.flac *.mp3 *.ogg *.oga *.m4a",
            ])
            .output()
        {
            Ok(out) if out.status.success() => crate::media::import(Path::new(
                String::from_utf8_lossy(&out.stdout).trim_end_matches('\n'),
            )),
            Ok(out) if out.status.code() == Some(1) => return,
            _ => Err("无法打开文件选择器，请安装 zenity".into()),
        };
        let _ = tx.try_send(match result {
            Ok(name) => (true, name),
            Err(e) => (false, e),
        });
    });
    rx
}
pub fn native_media(request: Value) -> Result<Value, String> {
    match request[0].as_str() {
        Some("animation-files") => Ok(json!({"custom":[]})),
        Some("animation-info")
            if request[1]
                .as_str()
                .and_then(crate::effects::movie::builtin)
                .is_some() =>
        {
            Ok(json!("4.0 秒 · 600 × 500 · WebP"))
        }
        Some("animation-credits") => {
            Command::new("zenity")
                .args([
                    "--info",
                    "--no-markup",
                    "--title=SNotice",
                    "--text",
                    include_str!("../../../assets/effects/CREDITS.txt"),
                ])
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        _ => Err("不支持此素材操作".into()),
    }
}
