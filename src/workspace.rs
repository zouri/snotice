//! The settings child owns the GPUI view. All persistent changes go through prefs/panel.
use crate::{panel, prefs};
use gpui::{prelude::*, *};
use gpui_component::{
    Root, Theme, ThemeMode,
    color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement,
    tooltip::Tooltip,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

mod animations;
mod controls;
mod editor;
mod effects;
mod icons;
mod library;
mod pages;
mod services;
mod sounds;
use controls::*;
use effects::DragState;
pub use icons::Assets;
use sounds::{Audio, media};

type Cx<'a> = Context<'a, Settings>;
type Done = std::result::Result<(), String>;
const SOURCES: [&str; 4] = ["HTTP", "局域网组播", "MQTT", "快捷键"];
const EFFECTS: [&str; 6] = [
    "系统通知",
    "边缘闪光",
    "全屏闪光",
    "弹幕",
    "提示音",
    "动画特效",
];
fn strv(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn kind(v: &Value) -> usize {
    v["type"].as_u64().unwrap_or(0).min(3) as usize
}
fn uid() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

unsafe extern "C" {
    fn panel_appearance(mode: i32);
}
pub fn appearance() {
    let mode = match strv(&prefs::current()["appearance"]) {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    };
    unsafe { panel_appearance(mode) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    List,
    Library(MediaTab),
    Logs,
    General,
    Services,
    Pick,
    Edit(Option<usize>),
    Detail(usize),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaTab {
    Sounds,
    Animations,
}
impl Page {
    pub fn from_tag(tag: i32) -> Self {
        match tag {
            6 => Self::Logs,
            17 => Self::General,
            _ => Self::List,
        }
    }
    fn logs(self) -> bool {
        matches!(self, Self::List | Self::Logs | Self::Detail(_))
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Modal {
    Service(&'static str, Option<usize>),
    Sounds,
}

pub struct Settings {
    ui: Ui,
    page: Page,
    cfg: Value,
    runtime: Value,
    logs: Value,
    // The unsaved draft and dialog fields never alias the last accepted config.
    data: Value,
    inputs: HashMap<String, Entity<InputState>>,
    colors: HashMap<&'static str, Entity<ColorPickerState>>,
    expanded: HashSet<String>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    modal: Option<Modal>,
    menu: Option<controls::Menu>,
    confirm: Option<(String, Rc<Callback>)>,
    toast: Option<(String, Instant)>,
    testing: bool,
    result: String,
    recording: bool,
    audio: Audio,
    animations: Value,
    library: library::Library,
    animation_preview: Option<animations::Preview>,
    fonts: Value,
    start: Instant,
    drag: Option<DragState>,
}
impl Settings {
    pub fn view(root: &Root) -> Entity<Self> {
        root.view().clone().downcast().ok().unwrap()
    }
    pub fn new(page: Page, w: &mut Window, cx: &mut Cx) -> Self {
        let mut s = Self {
            ui: Ui::new(cx.weak_entity()),
            page,
            cfg: prefs::current(),
            runtime: Value::Null,
            logs: Value::Null,
            data: Value::Null,
            inputs: HashMap::new(),
            colors: HashMap::new(),
            expanded: HashSet::new(),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            modal: None,
            menu: None,
            confirm: None,
            toast: None,
            testing: false,
            result: String::new(),
            recording: false,
            audio: Audio::default(),
            animations: Value::Null,
            library: Default::default(),
            animation_preview: None,
            fonts: Value::Null,
            start: Instant::now(),
            drag: None,
        };
        s.navigate(page, w, cx);
        cx.spawn(async move |weak, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if weak
                    .update(cx, |s, cx| {
                        if s.toast
                            .as_ref()
                            .is_some_and(|(_, time)| time.elapsed().as_millis() > 2600)
                        {
                            s.toast = None;
                            cx.notify()
                        }
                        if s.testing {
                            match panel::ask(json!(["test-result"])) {
                                Ok(Value::Null) => {}
                                result => {
                                    s.testing = false;
                                    s.result = result.map_or_else(|e| e, |v| strv(&v).to_owned());
                                    s.read_logs();
                                    cx.notify()
                                }
                            }
                        }
                        if last.elapsed().as_secs() >= 3 {
                            last = Instant::now();
                            if s.page.logs() && s.read_logs() {
                                cx.notify()
                            }
                        }
                        s.audio_tick(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        s
    }
    fn read_logs(&mut self) -> bool {
        if let Ok(v) = panel::ask(json!(["logs", false]))
            && v != self.logs
        {
            self.logs = v;
            true
        } else {
            false
        }
    }
    fn reload(&mut self) {
        self.cfg = prefs::current();
        if let Ok(status) = panel::ask(json!(["triggers"])) {
            self.runtime = status
        }
    }
    pub fn refresh(&mut self, cx: &mut Cx) {
        self.reload();
        cx.notify()
    }
    pub fn navigate(&mut self, page: Page, w: &mut Window, cx: &mut Cx) {
        if matches!(self.page, Page::Library(_)) {
            self.library.clear(w);
        }
        self.close_modal();
        self.page = page;
        self.scroll = ScrollHandle::new();
        self.expanded.clear();
        self.inputs.clear();
        self.colors.clear();
        self.testing = false;
        self.result.clear();
        self.recording = false;
        self.drag = None;
        self.toast = None;
        self.data = json!({"search":"","source":"","filter":"","query":"","form":{}});
        self.focus.focus(w);
        self.reload();
        if page.logs() {
            self.read_logs();
        }
        match page {
            Page::List => self.bind("/search", "搜索触发器", w, cx),
            Page::Detail(i) => self.init_detail(i, w, cx),
            Page::Library(tab) => {
                if let Err(e) = self.load_library(tab, cx) {
                    self.note(e);
                }
            }
            _ => {}
        }
        cx.notify();
    }
    fn close_modal(&mut self) {
        if self.modal == Some(Modal::Sounds) || self.page == Page::Library(MediaTab::Sounds) {
            self.stop_audio()
        }
        self.modal = None;
        self.menu = None;
        self.confirm = None;
        self.drag = None;
        self.inputs
            .retain(|k, _| !k.starts_with("/form/") && k != "/query");
        self.data["form"] = json!({});
    }
    fn save(&mut self, key: &str, value: Value) -> Done {
        prefs::set(key, value)?;
        self.cfg = prefs::current();
        if key == "appearance" {
            appearance()
        }
        if matches!(key, "hooks" | "services") {
            self.reload()
        }
        Ok(())
    }
    fn note(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()))
    }
    fn check(
        &mut self,
        text: impl Into<String>,
        cb: impl Fn(&mut Self, &mut Window, &mut Cx) -> Done + 'static,
    ) {
        self.confirm = Some((text.into(), Rc::new(cb)))
    }
    fn toggle(&mut self, key: String) {
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let k = &e.keystroke;
        let m = k.modifiers;
        if self.recording {
            if k.key == "escape" || k.key == "tab" {
                self.recording = false
            } else if (m.platform || m.alt || m.control)
                && k.key.len() == 1
                && k.key.as_bytes()[0].is_ascii_alphanumeric()
            {
                self.data["d"]["shortcut"] = json!(format!(
                    "{}{}{}{}{}",
                    if m.control { "⌃" } else { "" },
                    if m.alt { "⌥" } else { "" },
                    if m.shift { "⇧" } else { "" },
                    if m.platform { "⌘" } else { "" },
                    k.key.to_uppercase()
                ));
                self.recording = false;
            } else {
                self.note("请按住 Control、Option 或 Command 中的至少一个，再按字母或数字键")
            }
        } else if m.platform && !m.alt && !m.control && !m.shift && k.key == "w" {
            w.remove_window()
        } else if m.platform && !m.alt && !m.control && !m.shift && k.key == "q" {
            let _ = panel::ask(json!(["quit"]));
        } else if k.key == "escape" {
            if self.menu.take().is_none() && self.confirm.take().is_none() {
                self.close_modal()
            }
            self.focus.focus(w);
        } else if self.menu.is_some() && matches!(k.key.as_str(), "up" | "down" | "enter") {
            self.menu_key(&k.key, w, cx);
        } else {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }
}

impl Render for Settings {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let dark = match strv(&self.cfg["appearance"]) {
            "light" => false,
            "dark" => true,
            _ => matches!(
                w.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        if cx.global::<Theme>().mode != mode {
            Theme::change(mode, Some(w), cx)
        }
        self.ui.dark = dark;
        self.ui.next.set(0);
        self.sync_animation_preview(w, cx);
        let u = &self.ui;
        let small = w.viewport_size().width < px(851.);
        let padding = if small { 18. } else { 26. };
        let body = match self.page {
            Page::List => self.list(),
            Page::Library(tab) => self.library_page(tab),
            Page::General => self.general(),
            Page::Logs => self.history(),
            Page::Pick => self.pick(),
            Page::Detail(i) => self.detail(i),
            Page::Services => self.services(),
            Page::Edit(i) => self.editor(i),
        };
        let content = div()
            .id("content")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(padding))
            .pt(px(padding))
            .pb(px(18.))
            .child(body);
        let mut main = col().flex_1().min_w_0().h_full().child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(content)
                .vertical_scrollbar(&self.scroll),
        );
        if let Page::Edit(i) = self.page {
            main = main.child(
                row()
                    .justify_end()
                    .px(px(padding))
                    .py(px(16.))
                    .child(u.button("取消", back))
                    .child(u.primary(
                        if i.is_none() {
                            "创建触发器"
                        } else {
                            "保存修改"
                        },
                        |s, w, cx| s.commit(w, cx),
                    )),
            );
        }
        let end_drag = |s: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Cx| {
            if s.drag.take().is_some() {
                cx.notify();
            }
        };
        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .bg(u.bg())
            .text_color(u.fg())
            .text_size(px(14.))
            .line_height(px(21.))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    s.drag_to(e.position, w, cx)
                } else if s.drag.take().is_some() {
                    cx.notify()
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(end_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(end_drag))
            .child(self.sidebar(small))
            .child(main);
        if let Some(modal) = self.modal {
            let panel = match modal {
                Modal::Service(t, i) => self.service_form(t, i),
                Modal::Sounds => self.sound_manager(),
            };
            root = root.child(
                u.layer().child(
                    col()
                        .w(px(if modal == Modal::Sounds { 560. } else { 480. }))
                        .max_h(w.viewport_size().height - px(60.))
                        .rounded_lg()
                        .bg(u.bg())
                        .shadow_lg()
                        .child(
                            div()
                                .id("dialog")
                                .overflow_y_scroll()
                                .p(px(24.))
                                .child(panel),
                        ),
                ),
            );
        }
        if let Some((msg, cb)) = &self.confirm {
            let cb = cb.clone();
            root = root.child(
                u.layer().child(
                    col()
                        .bg(u.bg())
                        .rounded_lg()
                        .shadow_lg()
                        .p(px(24.))
                        .w(px(400.))
                        .gap_5()
                        .child(msg.clone())
                        .child(
                            row()
                                .justify_end()
                                .child(u.button("取消", |s, _, _| {
                                    s.confirm = None;
                                    Ok(())
                                }))
                                .child(u.primary("确认", move |s, w, cx| {
                                    s.confirm = None;
                                    cb(s, w, cx)
                                })),
                        ),
                ),
            );
        }
        if let Some(m) = &self.menu {
            root = root.child(self.menu_view(m, w))
        }
        if let Some((msg, _)) = &self.toast {
            root = root.child(
                div()
                    .absolute()
                    .right(px(18.))
                    .top(px(18.))
                    .max_w(px(520.))
                    .bg(rgb(0x223044))
                    .text_color(white())
                    .rounded_lg()
                    .p(px(15.))
                    .child(msg.clone()),
            )
        }
        root
    }
}
fn back(s: &mut Settings, w: &mut Window, cx: &mut Cx) -> Done {
    s.navigate(Page::List, w, cx);
    Ok(())
}
