#![cfg_attr(windows, windows_subsystem = "windows")]
mod effects;
mod hooks;
mod hotkeys;
mod media;
mod notification;
mod server;
mod triggers;
use gpui::{prelude::*, *};
use std::sync::OnceLock;
mod platform;
static EVENTS: OnceLock<async_channel::Sender<i32>> = OnceLock::new();
fn command(tag: i32) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.try_send(tag);
    }
}

mod panel;
mod prefs;
mod workspace;
use workspace::Settings;

fn resident_lock(path: &std::path::Path) -> Result<std::fs::File, String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::options()
        .create(true)
        .append(true)
        .open(path.with_added_extension("lock"))
        .map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|e| format!("无法锁定配置，SNotice 可能已在运行: {e}"))?;
    Ok(file)
}

#[core::prelude::v1::test]
fn resident_lock_survives_config_replacement() {
    let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let guard = resident_lock(&path).unwrap();
    snotice_core::storage::write(&path, &serde_json::json!({})).unwrap();
    assert!(resident_lock(&path).is_err());
    drop(guard);
    drop(resident_lock(&path).unwrap());
    std::fs::remove_file(path.with_added_extension("lock")).unwrap();
    std::fs::remove_file(path).unwrap();
}

fn main() {
    // Package verification must not start GPUI, register a tray or bind a port.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        println!("SNotice {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let child = std::env::args_os().any(|a| a == "--panel-child");
    let _resident = (!child).then(|| {
        snotice_core::storage::config_path()
            .and_then(|p| resident_lock(&p))
            .unwrap_or_else(|e| {
                eprintln!("{e}");
                std::process::exit(1);
            })
    });
    Application::new()
        .with_assets(workspace::Assets)
        .run(move |cx| {
            let (tx, rx) = async_channel::unbounded();
            EVENTS.set(tx).unwrap();

            let startup = if child {
                panel::connect()
            } else {
                effects::init(cx);
                platform::install().and_then(|()| server::start())
            };
            if let Err(error) = startup {
                eprintln!("SNotice startup failed: {error}");
                std::process::exit(1);
            }
            if !child {
                platform::refresh_tray();
            }
            if child {
                gpui_component::init(cx);
                workspace::appearance();
                cx.on_window_closed(|cx| cx.quit()).detach();
            }
            cx.spawn(async move |cx| {
                let mut panel_process = panel::Panel::new();
                let mut settings: Option<WindowHandle<gpui_component::Root>> = None;
                while let Ok(tag) = rx.recv().await {
                    if cx
                        .update(|cx| match tag {
                            18 if !child => platform::refresh_tray(),
                            19 if !child => {
                                if !panel_process.request_quit() {
                                    cx.quit();
                                }
                            }
                            19 if child => {
                                if let Some(handle) = settings {
                                    cx.activate(true);
                                    let _ = handle.update(cx, |root, w, cx| {
                                        w.activate_window();
                                        Settings::view(root)
                                            .update(cx, |s, cx| s.request_quit(w, cx));
                                    });
                                } else {
                                    let _ = panel::ask(serde_json::json!(["quit"]));
                                }
                            }
                            14 | 15 if !child => {
                                let key = if tag == 14 {
                                    "showNotifications"
                                } else {
                                    "showSound"
                                };
                                if let Err(e) = prefs::set(
                                    key,
                                    serde_json::json!(platform::tray_state(tag) == 0),
                                ) {
                                    eprintln!("tray: {e}")
                                } else {
                                    platform::refresh_tray();
                                    panel_process.refresh_settings()
                                }
                            }
                            7 | 16 if child => {
                                if tag == 16
                                    && let Ok(c) = panel::ask(serde_json::json!(["config"]))
                                {
                                    prefs::sync_child(c);
                                }
                                if let Some(handle) = settings {
                                    let _ = handle.update(cx, |root, w, cx| {
                                        Settings::view(root).update(cx, |s, cx| s.refresh(w, cx));
                                    });
                                }
                            }
                            1 | 6 | 17 if !child => {
                                if let Err(e) = panel_process.send(tag) {
                                    eprintln!("UI: {e}")
                                }
                            }
                            1 | 6 | 17 => {
                                let page = workspace::Page::from_tag(tag);
                                cx.activate(true);
                                if settings.is_some_and(|s| {
                                    s.update(cx, |root, w, cx| {
                                        Settings::view(root)
                                            .update(cx, |s, cx| s.show_page(page, w, cx));
                                        w.activate_window()
                                    })
                                    .is_ok()
                                }) {
                                    return;
                                }
                                settings = Some(
                                    cx.open_window(
                                        WindowOptions {
                                            // GPUI builds its first scene before open_window returns.
                                            show: platform::SHOW_ON_CREATE,
                                            window_bounds: Some(WindowBounds::Windowed(
                                                Bounds::centered(
                                                    None,
                                                    size(px(966.), px(686.)),
                                                    cx,
                                                ),
                                            )),
                                            titlebar: Some(TitlebarOptions {
                                                title: Some("SNotice".into()),
                                                ..Default::default()
                                            }),
                                            is_resizable: true,
                                            window_min_size: Some(size(px(800.), px(540.))),
                                            ..Default::default()
                                        },
                                        |window, cx| {
                                            let view = cx.new(|cx| Settings::new(page, window, cx));
                                            window.defer(cx, |window, _| window.activate_window());
                                            cx.new(|cx| gpui_component::Root::new(view, window, cx))
                                        },
                                    )
                                    .unwrap(),
                                );
                            }
                            12 if !child => panel_process.refresh_status(),
                            20 if child => {
                                if let Some(handle) = settings {
                                    let _ = handle.update(cx, |root, _, cx| {
                                        Settings::view(root).update(cx, |s, cx| {
                                            s.note("预览投递失败，请检查通知权限、媒体文件和设备");
                                            cx.notify();
                                        });
                                    });
                                }
                            }
                            4 => cx.quit(),
                            256.. if !child => hotkeys::fire(tag),
                            _ => {}
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        });
}
