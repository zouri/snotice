//! The resident GPUI event loop owns every surface. IPC and HTTP only enqueue requests.
pub(crate) mod movie;
mod paint;
use crate::platform;
use gpui::{prelude::*, *};
use paint::Layer;
use serde_json::Value;
use std::{collections::HashMap, rc::Rc, sync::OnceLock, time::Instant};
use tokio::sync::oneshot;

enum Request {
    Show(Value, oneshot::Sender<i32>),
    Clear,
}
static QUEUE: OnceLock<async_channel::Sender<Request>> = OnceLock::new();

pub async fn send(data: Value) -> i32 {
    let Some(tx) = QUEUE.get() else { return 503 };
    let (reply, rx) = oneshot::channel();
    if tx.try_send(Request::Show(data, reply)).is_err() {
        return 503;
    }
    tokio::time::timeout(std::time::Duration::from_secs(5), rx)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or(503)
}

pub fn reset() {
    if let Some(tx) = QUEUE.get() {
        let _ = tx.try_send(Request::Clear);
    }
}

pub fn init(cx: &mut App) {
    let (tx, rx) = async_channel::unbounded();
    assert!(QUEUE.set(tx).is_ok());
    cx.spawn(async move |cx| {
        let mut windows = HashMap::<DisplayId, WindowHandle<Surface>>::new();
        while let Ok(request) = rx.recv().await {
            if cx
                .update(|cx| {
                    windows.retain(|_, w| w.read(cx).is_ok());
                    match request {
                        Request::Clear => {
                            for w in windows.values() {
                                let _ = w.update(cx, |surface, w, cx| surface.clear(w, cx));
                            }
                        }
                        Request::Show(data, done) => {
                            if !done.is_closed() {
                                let result = show(&mut windows, data, cx);
                                if let Err(e) = &result {
                                    eprintln!("Overlay: {e}");
                                }
                                let _ = done.send(if result.is_ok() { 200 } else { 500 });
                            }
                        }
                    }
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
}

// Existing surfaces must keep their layers if any new display cannot be shown.
fn activate<T>(
    items: &[T],
    mut set_visible: impl FnMut(&T, bool) -> Result<(), String>,
) -> Result<(), String> {
    for (i, item) in items.iter().enumerate() {
        if let Err(error) = set_visible(item, true) {
            for opened in items[..=i].iter().rev() {
                let _ = set_visible(opened, false);
            }
            return Err(error);
        }
    }
    Ok(())
}

#[core::prelude::v1::test]
fn second_display_failure_hides_only_new_surfaces() {
    let mut visible = [true, false, false, false];
    let result = activate(&[1, 2, 3], |&i, show| {
        visible[i] = show;
        if show && i == 2 {
            Err("failed".into())
        } else {
            Ok(())
        }
    });
    assert!(result.is_err());
    assert_eq!(visible, [true, false, false, false]);
}

fn show(
    windows: &mut HashMap<DisplayId, WindowHandle<Surface>>,
    data: Value,
    cx: &mut App,
) -> Result<(), String> {
    let displays = match data["display"].as_str() {
        Some("all") => cx.displays(),
        Some("cursor") => cx
            .displays()
            .into_iter()
            .find(|d| platform::cursor_display(d.id().into()))
            .or_else(|| cx.primary_display())
            .into_iter()
            .collect(),
        _ => cx.primary_display().into_iter().collect(),
    };
    if displays.is_empty() {
        return Err("没有可用显示器".into());
    }
    let reduced = platform::reduce_motion();
    let mut targets = Vec::new();
    for d in &displays {
        let id = d.id();
        let bounds = d.bounds();
        let handle = if let Some(handle) = windows.get(&id) {
            *handle
        } else {
            // GPUI maps X11 popups before we can clear the input shape.
            #[cfg(target_os = "linux")]
            let bounds = Bounds::new(bounds.origin, size(px(1.), px(1.)));
            let handle = cx
                .open_window(
                    WindowOptions {
                        display_id: Some(id),
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        kind: WindowKind::PopUp,
                        titlebar: None,
                        focus: false,
                        show: false,
                        is_movable: false,
                        is_resizable: false,
                        is_minimizable: false,
                        window_background: WindowBackgroundAppearance::Transparent,
                        ..Default::default()
                    },
                    |_, cx| cx.new(|_| Surface::default()),
                )
                .map_err(|e| e.to_string())?;
            windows.insert(id, handle);
            handle
        };
        let layer = handle
            .update(cx, |_, w, _| Layer::new(&data, bounds.size, reduced, w))
            .map_err(|e| e.to_string())??;
        targets.push((id, handle, layer));
    }
    let mut inactive = Vec::new();
    for (id, handle, _) in &targets {
        if handle
            .read(cx)
            .map_err(|e| e.to_string())?
            .layers
            .is_empty()
        {
            inactive.push((*id, *handle));
        }
    }
    activate(&inactive, |&(id, handle), visible| {
        handle
            .update(cx, |_, w, _| {
                if visible {
                    platform::show_overlay(w, id.into())
                } else {
                    platform::hide_overlay(w);
                    Ok(())
                }
            })
            .map_err(|e| e.to_string())?
    })?;
    let channel = targets[0].2.timeline.channel;
    // A replacement can target a different monitor; leave unrelated channels alone.
    for (id, w) in windows.iter() {
        if !targets.iter().any(|(target, _, _)| target == id) {
            let _ = w.update(cx, |s, w, cx| {
                s.retain(w, |l| l.timeline.channel != channel);
                if s.layers.is_empty() {
                    s.clear(w, cx);
                } else {
                    cx.notify();
                }
            });
        }
    }
    let now = Instant::now();
    for (_, handle, mut layer) in targets {
        layer.start = now;
        handle
            .update(cx, |s, w, cx| {
                s.retain(w, |l| l.timeline.channel != channel);
                s.layers.push(Rc::new(layer));
                s.layers.sort_by_key(|l| l.timeline.channel as u8);
                s.schedule(w, cx);
                cx.notify();
            })
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[derive(Default)]
struct Surface {
    layers: Vec<Rc<Layer>>,
    expiry: Option<Task<()>>,
}
impl Surface {
    fn retain(&mut self, w: &mut Window, keep: impl Fn(&Layer) -> bool) {
        self.layers.retain(|l| {
            let active = keep(l);
            if !active {
                l.release(w);
            }
            active
        });
    }
    fn clear(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.retain(w, |_| false);
        self.expiry = None;
        platform::hide_overlay(w);
        cx.notify();
    }
    fn schedule(&mut self, w: &Window, cx: &mut Context<Self>) {
        let deadline = self.layers.iter().map(|layer| layer.end()).min().unwrap();
        self.expiry = Some(cx.spawn_in(w, async move |weak, cx| {
            cx.background_executor()
                .timer(deadline.saturating_duration_since(Instant::now()))
                .await;
            let _ = weak.update_in(cx, |s, w, cx| {
                let now = Instant::now();
                s.retain(w, |l| l.end() > now);
                if s.layers.is_empty() {
                    s.clear(w, cx);
                } else {
                    s.schedule(w, cx);
                    cx.notify();
                }
            });
        }));
    }
}
impl Render for Surface {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let layers = self.layers.clone();
        if layers.iter().any(|l| !l.timeline.reduced) {
            w.request_animation_frame();
        }
        canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let now = Instant::now();
                for layer in layers {
                    if let Some(t) = layer
                        .timeline
                        .phase(now.duration_since(layer.start).as_secs_f64())
                    {
                        layer.paint(bounds, t, w, cx);
                    }
                }
            },
        )
        .size_full()
    }
}
