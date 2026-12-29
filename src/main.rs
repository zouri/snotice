mod hooks;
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
mod settings;
mod workspace;
use settings::Settings;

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
    if tag >= 8 {
        let sound = serde_json::json!({
            "title":"", "message":"", "category":"", "showSound":true,
            "soundName":prefs::SOUNDS[(tag-8) as usize], "soundVolume":config["soundVolume"]
        })
        .to_string();
        unsafe { show_native(8, sound.as_ptr(), sound.len(), 0.) }
        return;
    }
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
    Application::new().run(move |cx| {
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
            cx.on_window_closed(|cx| cx.quit()).detach();
        }
        cx.spawn(async move |cx| {
            let mut panel_process = panel::Panel::new();
            let mut settings: Option<WindowHandle<Settings>> = None;
            while let Ok(tag) = rx.recv().await {
                if cx
                    .update(|cx| match tag {
                        14 | 15 if !child => {
                            let key = if tag == 14 {
                                "showNotifications"
                            } else {
                                "showSound"
                            };
                            if let Err(e) = prefs::set(key, serde_json::json!(tray_state(tag) == 0))
                            {
                                eprintln!("tray: {e}")
                            } else {
                                panel_process.refresh_settings()
                            }
                        }
                        16 if child => {
                            if let Ok(c) = panel::ask(serde_json::json!(["config"])) {
                                prefs::sync_child(c);
                                workspace::refresh();
                            }
                        }
                        1 | 6 | 17 if !child => {
                            if let Err(e) = panel_process.send(tag) {
                                eprintln!("UI: {e}")
                            }
                        }
                        1 | 6 | 17 => {
                            workspace::open(match tag {
                                6 => 1,
                                17 => 2,
                                _ => 0,
                            });
                            if tag == 6 {
                                panel::refresh(false);
                            }
                            cx.activate(true);
                            if settings.is_some_and(|s| {
                                s.update(cx, |s, w, cx| {
                                    s.navigate(tag == 6);
                                    cx.notify();
                                    w.activate_window()
                                })
                                .is_ok()
                            }) {
                                return;
                            }
                            settings = Some(
                                cx.open_window(
                                    WindowOptions {
                                        window_bounds: Some(WindowBounds::Windowed(
                                            Bounds::centered(None, size(px(966.), px(686.)), cx),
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
                                        cx.new(|cx| {
                                            cx.observe_window_appearance(window, |_, _, cx| {
                                                cx.notify()
                                            })
                                            .detach();
                                            Settings::new(tag == 6)
                                        })
                                    },
                                )
                                .unwrap(),
                            );
                        }
                        2 | 3 | 8..=11 if child => {
                            let _ = panel::ask(serde_json::json!(["preview", tag]));
                        }
                        2 | 3 | 8..=11 => preview(tag),
                        12 if !child => panel_process.refresh_status(),
                        7 if child => {
                            workspace::refresh();
                            if let Some(s) = settings {
                                let _ = s.update(cx, |s, _, cx| {
                                    s.refresh_status();
                                    cx.notify()
                                });
                            }
                        }
                        13 if child => {
                            if let Some(s) = settings {
                                let _ = s.update(cx, |s, _, cx| {
                                    s.advanced();
                                    cx.notify()
                                });
                            }
                        }
                        4 => cx.quit(),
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
