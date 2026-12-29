mod hooks;
mod hotkeys;
mod notification;
mod server;
mod triggers;
use gpui::{prelude::*, *};
use std::sync::OnceLock;
unsafe extern "C" {
    fn install();
    fn show_native(kind: i32, bytes: *const u8, len: usize, seconds: f64);
}

static EVENTS: OnceLock<async_channel::Sender<i32>> = OnceLock::new();
#[unsafe(no_mangle)]
pub extern "C" fn command(tag: i32) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.try_send(tag);
    }
}

mod panel;
mod prefs;
mod workspace;
use workspace::Settings;

#[unsafe(no_mangle)]
pub extern "C" fn tray_state(tag: i32) -> i32 {
    let c = prefs::current();
    match tag {
        14 => i32::from(c["showNotifications"] == true),
        15 => i32::from(c["showSound"] == true),
        _ => c["hooks"].as_array().map_or(0, |a| a.len() as i32),
    }
}

fn preview(tag: i32) {
    let config = prefs::current();
    let category = if tag == 2 { "flash_edge" } else { "barrage" };
    let input = serde_json::json!({
        "title":"SNotice", "message":"SNotice   ·   构建完成", "category":category
    });
    if let Ok(mut notice) = notification::normalize(&input, &config) {
        let mut seconds = config["previewSeconds"].as_f64().unwrap();
        if tag == 2 {
            let cycle = notice["flashDuration"].as_f64().unwrap() / 1000.;
            let repeats = (seconds / cycle).round().max(1.) as u32;
            notice["edgeRepeat"] = serde_json::json!(repeats);
            seconds = cycle * f64::from(repeats);
        }
        let bytes = notice.to_string();
        unsafe { show_native(tag, bytes.as_ptr(), bytes.len(), seconds) }
    }
}

fn main() {
    Application::new()
        .with_assets(workspace::Assets)
        .run(move |cx| {
            let (tx, rx) = async_channel::unbounded();
            EVENTS.set(tx).unwrap();
            let child = std::env::args().any(|a| a == "--panel-child");
            let startup = if child {
                panel::connect()
            } else {
                unsafe { install() }
                server::start()
            };
            if let Err(error) = startup {
                eprintln!("SNotice startup failed: {error}");
                std::process::exit(1);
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
                            14 | 15 if !child => {
                                let key = if tag == 14 {
                                    "showNotifications"
                                } else {
                                    "showSound"
                                };
                                if let Err(e) =
                                    prefs::set(key, serde_json::json!(tray_state(tag) == 0))
                                {
                                    eprintln!("tray: {e}")
                                } else {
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
                                    let _ = handle.update(cx, |root, _, cx| {
                                        Settings::view(root).update(cx, |s, cx| s.refresh(cx));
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
                                            .update(cx, |s, cx| s.navigate(page, w, cx));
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
                                            show: false,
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
                            2 | 3 if !child => preview(tag),
                            12 if !child => panel_process.refresh_status(),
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
