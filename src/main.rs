mod notification;
mod server;
use gpui::{prelude::*, *};
use std::sync::OnceLock;
unsafe extern "C" {
    fn install();
    fn show_native(
        kind: i32,
        seconds: f64,
        style: *const std::ffi::c_char,
        display: *const std::ffi::c_char,
    );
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
use settings::Settings;

fn caption(text: &str, font: i32, color: i32, width: i32) -> impl IntoElement {
    div()
        .w(px(width as f32))
        .text_size(px(font as f32))
        .line_height(px((font + 8) as f32))
        .whitespace_nowrap()
        .text_color(rgb(color as u32))
        .child(text.to_owned())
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
                        1 | 6 if !child => {
                            if let Err(e) = panel_process.send(tag) {
                                eprintln!("UI: {e}")
                            }
                        }
                        1 | 6 => {
                            if tag == 6 {
                                panel::refresh(false);
                            }
                            cx.activate(true);
                            if settings.is_some_and(|s| {
                                s.update(cx, |s, w, cx| {
                                    s.logs = tag == 6;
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
                                            Bounds::centered(None, size(px(520.), px(350.)), cx),
                                        )),
                                        titlebar: Some(TitlebarOptions {
                                            title: Some("通知设置".into()),
                                            ..Default::default()
                                        }),
                                        is_resizable: false,
                                        ..Default::default()
                                    },
                                    |_, cx| cx.new(|_| Settings::new(tag == 6)),
                                )
                                .unwrap(),
                            );
                        }
                        2 | 3 if child => {
                            let _ = panel::ask(serde_json::json!(["preview", tag]));
                        }
                        2 | 3 => {
                            let c = prefs::current();
                            let arg =
                                |k: &str| std::ffi::CString::new(c[k].as_str().unwrap()).unwrap();
                            let style = arg("defaultEdgeStyle");
                            let display = arg("display");
                            unsafe {
                                show_native(
                                    tag,
                                    c["previewSeconds"].as_u64().unwrap() as f64,
                                    style.as_ptr(),
                                    display.as_ptr(),
                                )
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
