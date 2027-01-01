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
mod drafts;
mod editor;
mod effects;
mod icons;
mod keyboard;
mod layout;
mod library;
mod pages;
mod services;
mod sounds;
use controls::*;
use drafts::{Drafts, Leave};
use editor::Step;
use effects::DragState;
pub use icons::Assets;
use sounds::{Audio, media};

type Cx<'a> = Context<'a, Settings>;
type Done = std::result::Result<(), String>;
const SOURCES: [&str; 4] = ["HTTP", "局域网组播", "MQTT", "快捷键"];
const SOURCE_TITLES: [&str; 4] = ["HTTP 请求", "UDP 组播", "MQTT 订阅", "全局快捷键"];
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

pub fn appearance() {
    let mode = match strv(&prefs::current()["appearance"]) {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    };
    if let Some(apply) = crate::platform::NATIVE_APPEARANCE {
        apply(mode);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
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
pub use crate::platform::MediaKind as MediaTab;
impl Page {
    fn defer_logs(self, scrolled: bool, expanded: &HashSet<String>) -> bool {
        matches!(self, Self::Logs | Self::Detail(_))
            && (scrolled || expanded.iter().any(|k| k.starts_with("log-")))
    }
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
    fn browsable(self) -> bool {
        matches!(
            self,
            Self::List | Self::Logs | Self::Services | Self::Library(_)
        )
    }
}

// Details render a subset, but the next page still needs the full history.
fn same_records(old: &Value, new: &Value, hook: Option<&Value>) -> bool {
    let Some(hook) = hook else { return old == new };
    let belongs = |row: &&Value| row["hook"] == *hook;
    arr(old)
        .iter()
        .filter(belongs)
        .eq(arr(new).iter().filter(belongs))
}
#[derive(Clone, Copy, PartialEq)]
enum Modal {
    Service(&'static str, Option<usize>),
    Sounds,
}

struct BrowseState {
    filters: Value,
    scroll: ScrollHandle,
    row_anchor: Rc<Cell<Option<layout::RowAnchor>>>,
    expanded: HashSet<String>,
    history: Option<Value>,
}

pub struct Settings {
    layout: layout::Layout,
    viewport: Size<Pixels>,
    sections: Vec<layout::Section>,
    browse: HashMap<Page, BrowseState>,
    ui: Ui,
    page: Page,
    cfg: Value,
    runtime: Value,
    agents: Value,
    logs: Value,
    pending_logs: Option<Value>,
    drafts: Drafts,
    dialog_scroll: ScrollHandle,
    // The unsaved draft and dialog fields never alias the last accepted config.
    data: Value,
    inputs: HashMap<String, Entity<InputState>>,
    colors: HashMap<&'static str, Entity<ColorPickerState>>,
    expanded: HashSet<String>,
    scroll: ScrollHandle,
    row_anchor: Rc<Cell<Option<layout::RowAnchor>>>,
    focus: FocusHandle,
    keys: keyboard::Keyboard,
    modal: Option<Modal>,
    menu: Option<controls::Menu>,
    confirm: Option<(&'static str, String, Rc<Callback>)>,
    toast: Option<(String, Instant)>,
    testing: Option<Task<()>>,
    log_request: Option<Task<()>>,
    result: String,
    recording: bool,
    audio: Audio,
    animations: Value,
    library: library::Library,
    animation_preview: Option<animations::Preview>,
    fonts: Value,
    start: Instant,
    paused_at: Option<Instant>,
    reduced_motion: bool,
    drag: Option<DragState>,
}
impl Settings {
    pub fn view(root: &Root) -> Entity<Self> {
        root.view().clone().downcast().ok().unwrap()
    }
    pub fn new(page: Page, w: &mut Window, cx: &mut Cx) -> Self {
        let mut s = Self {
            layout: layout::Layout::for_window(w.viewport_size().width.into(), false),
            viewport: w.viewport_size(),
            sections: Vec::new(),
            browse: HashMap::new(),
            ui: Ui::new(cx.weak_entity()),
            page,
            cfg: prefs::current(),
            runtime: Value::Null,
            agents: json!({}),
            logs: Value::Null,
            pending_logs: None,
            drafts: Drafts::default(),
            dialog_scroll: ScrollHandle::new(),
            data: Value::Null,
            inputs: HashMap::new(),
            colors: HashMap::new(),
            expanded: HashSet::new(),
            scroll: ScrollHandle::new(),
            row_anchor: Default::default(),
            focus: cx.focus_handle(),
            keys: keyboard::Keyboard::new(cx),
            modal: None,
            menu: None,
            confirm: None,
            toast: None,
            testing: None,
            log_request: None,
            result: String::new(),
            recording: false,
            audio: Audio::default(),
            animations: Value::Null,
            library: Default::default(),
            animation_preview: None,
            fonts: Value::Null,
            start: Instant::now(),
            paused_at: (!w.is_window_active()).then(Instant::now),
            reduced_motion: crate::platform::reduce_motion(),
            drag: None,
        };
        s.navigate(page, w, cx);
        s.sync_theme(w, cx);
        cx.observe_window_appearance(w, |s, w, cx| s.sync_theme(w, cx))
            .detach();
        cx.observe_window_activation(w, |s, w, cx| {
            if w.is_window_active() {
                s.resume_previews();
                s.sync_theme(w, cx);
            } else {
                s.paused_at.get_or_insert_with(Instant::now);
                s.drag = None;
                s.recording = false;
                s.keys.suppress_enter = false;
                if s.menu.is_some() {
                    s.restore_menu(w);
                }
            }
            cx.notify();
        })
        .detach();
        // Route navigation before gpui-component's Root and multiline input Tab bindings.
        let view = cx.weak_entity();
        let window = w.window_handle();
        cx.intercept_keystrokes(move |e, w, cx| {
            if w.window_handle() == window {
                let _ = view.update(cx, |s: &mut Self, cx| s.key(&e.keystroke, w, cx));
            }
        })
        .detach();
        let weak = cx.weak_entity();
        w.on_window_should_close(cx, move |w, cx| {
            weak.update(cx, |s: &mut Self, cx| !s.guard(Leave::Close, w, cx))
                .unwrap_or(true)
        });
        cx.spawn(async move |weak, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if weak
                    .update(cx, |s, cx| {
                        if matches!(s.page, Page::Edit(_)) {
                            let reduced = crate::platform::reduce_motion();
                            if reduced != s.reduced_motion {
                                s.reduced_motion = reduced;
                                cx.notify();
                            }
                        }
                        if s.toast
                            .as_ref()
                            .is_some_and(|(_, time)| time.elapsed().as_millis() > 2600)
                        {
                            s.toast = None;
                            cx.notify()
                        }
                        if last.elapsed().as_secs() >= 3 {
                            last = Instant::now();
                            if s.page.logs() && s.log_request.is_none() {
                                s.read_logs(false, cx)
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
    // Drop the page-owned task on navigation so a late response can't replace a new view.
    fn read_logs(&mut self, force: bool, cx: &mut Cx) {
        self.log_request = Some(cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async { panel::ask(json!(["logs", false])) })
                .await;
            let _ = weak.update(cx, |s, cx| {
                s.log_request = None;
                if let Ok(logs) = result
                    && s.update_logs(logs, force)
                {
                    cx.notify();
                }
            });
        }));
    }
    fn update_logs(&mut self, v: Value, force: bool) -> bool {
        let hook = match self.page {
            Page::Detail(i) => Some(&self.cfg["hooks"][i]["id"]),
            _ => None,
        };
        if same_records(&self.logs, &v, hook) {
            return self.pending_logs.take().is_some();
        }
        if force
            || self
                .pending_logs
                .as_ref()
                .is_none_or(|old| !same_records(old, &v, hook))
        {
            if !force
                && (self.pending_logs.is_some()
                    || self
                        .page
                        .defer_logs(self.scroll.offset().y < px(0.), &self.expanded))
            {
                self.pending_logs = Some(v);
            } else {
                self.apply_logs(v);
            }
            true
        } else {
            false
        }
    }
    fn apply_logs(&mut self, logs: Value) {
        self.pending_logs = None;
        if self.expanded.iter().any(|k| k.starts_with("log-")) {
            let ids: HashSet<_> = arr(&logs).iter().filter_map(|v| v["id"].as_u64()).collect();
            self.expanded.retain(|k| {
                k.strip_prefix("log-")
                    .is_none_or(|id| id.parse::<u64>().is_ok_and(|n| ids.contains(&n)))
            });
        }
        self.logs = logs;
    }
    fn reload(&mut self) {
        self.cfg = prefs::current();
        if self.page == Page::Services {
            for agent in snotice_core::agent::AgentId::ALL {
                self.agents[agent.key()] = panel::ask(json!(["agent", agent.key(), "status"]))
                    .map(|v| json!({"status":v["status"],"path":v["path"]}))
                    .unwrap_or_else(|e| json!({"error":e}));
            }
        }
        if let Ok(status) = panel::ask(json!(["triggers"])) {
            self.runtime = status
        }
    }
    pub fn refresh(&mut self, w: &mut Window, cx: &mut Cx) {
        let previous = self.cfg["appearance"].clone();
        self.reload();
        if previous != self.cfg["appearance"] {
            appearance();
            self.sync_theme(w, cx);
        }
        cx.notify()
    }
    pub fn show_page(&mut self, page: Page, w: &mut Window, cx: &mut Cx) {
        if page == self.page {
            // Reopening an existing window is not a navigation. Keep the focus tree.
            self.refresh(w, cx);
        } else {
            self.navigate(page, w, cx);
        }
    }
    pub fn navigate(&mut self, page: Page, w: &mut Window, cx: &mut Cx) {
        if self.guard(Leave::Go(page), w, cx) {
            return;
        }
        self.drafts = Drafts::default();
        self.keys.reset();
        self.pending_logs = None;
        if matches!(self.page, Page::Library(_)) {
            self.library.clear(w);
        }
        self.close_modal();
        if self.page.browsable() && self.data["source"].is_string() {
            // Preserve the rows behind a saved offset even if another page polls newer logs.
            let reading = self.page == Page::Logs
                && self
                    .page
                    .defer_logs(self.scroll.offset().y < px(0.), &self.expanded);
            self.browse.insert(self.page, BrowseState {
                filters: json!({"search":self.data["search"],"source":self.data["source"],"filter":self.data["filter"]}),
                scroll: self.scroll.clone(),
                row_anchor: self.row_anchor.clone(),
                expanded: std::mem::take(&mut self.expanded),
                history: reading.then(|| self.logs.clone()),
            });
        }
        self.page = page;
        self.reduced_motion = crate::platform::reduce_motion();
        self.scroll = ScrollHandle::new();
        self.row_anchor = Default::default();
        self.expanded.clear();
        self.inputs.clear();
        self.colors.clear();
        self.testing = None;
        self.log_request = None;
        self.result.clear();
        self.recording = false;
        self.drag = None;
        self.toast = None;
        self.data = json!({"search":"","source":"","filter":"","query":"","form":{}});
        let mut reading = false;
        if let Some(saved) = self.browse.remove(&page) {
            self.scroll = saved.scroll;
            self.row_anchor = saved.row_anchor;
            self.expanded = saved.expanded;
            if let Some(rows) = saved.history {
                self.logs = rows;
                reading = true;
            }
            for key in ["search", "source", "filter"] {
                self.data[key] = saved.filters[key].clone();
            }
        }
        self.init_sections(cx);
        self.focus.focus(w);
        self.reload();
        if matches!(page, Page::List | Page::Detail(_)) {
            // Refresh once per visit, never scan the filesystem while rendering rows.
            let rules = arr(&self.cfg["hooks"]);
            if rules.iter().any(|r| {
                matches!(
                    strv(&r["cfg"]["tone"]).split_once(':'),
                    Some(("custom" | "system", _))
                )
            }) {
                self.audio.library = media(json!(["list", false])).unwrap_or_default();
            }
            if crate::platform::desktop().custom_movies()
                && rules
                    .iter()
                    .any(|r| strv(&r["cfg"]["animation"]).starts_with("custom:"))
            {
                self.animations = media(json!(["animation-files"])).unwrap_or_default();
            }
        }
        if page.logs() {
            self.read_logs(!reading, cx);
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
        self.drafts.service = None;
        self.drafts.error = None;
        self.dialog_scroll = ScrollHandle::new();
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
        if matches!(key, "hooks" | "services") {
            self.reload()
        }
        Ok(())
    }
    pub(crate) fn note(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()))
    }
    fn check(
        &mut self,
        action: &'static str,
        text: impl Into<String>,
        cb: impl Fn(&mut Self, &mut Window, &mut Cx) -> Done + 'static,
    ) {
        self.confirm = Some((action, text.into(), Rc::new(cb)))
    }
    fn toggle(&mut self, key: String) {
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
    }
    fn key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        let m = k.modifiers;
        if k.key == "enter" {
            // Inputs commit on key-down. Don't reactivate the restored button on key-up.
            self.keys.suppress_enter = self.menu.is_some()
                || self.recording
                || self
                    .inputs
                    .values()
                    .any(|input| input.focus_handle(cx).is_focused(w));
        }
        if k.key == "tab" && !m.platform && !m.alt && !m.control {
            self.recording = false;
            self.advance(m.shift, w, cx);
        } else if self.recording {
            if k.key == "escape" || k.key == "tab" {
                self.recording = false
            } else if let Some(shortcut) =
                snotice_core::Shortcut::new([m.control, m.alt, m.shift, m.platform], &k.key)
            {
                self.data["d"]["shortcut"] = json!(shortcut.to_string());
                self.recording = false;
            } else {
                self.note(crate::platform::desktop().shortcut_hint())
            }
        } else if self.drafts.pending.is_some() {
            if k.key == "escape" {
                self.resume_edit(w, cx);
            } else if matches!(k.key.as_str(), "space" | "enter") {
                return;
            }
        } else if m.secondary() && m.number_of_modifiers() == 1 && k.key == "w" {
            self.leave(Leave::Close, w, cx);
        } else if m.secondary() && m.number_of_modifiers() == 1 && k.key == "q" {
            self.leave(Leave::Quit, w, cx);
        } else if k.key == "escape" {
            if self.menu.is_some() {
                self.restore_menu(w);
            } else if self.confirm.is_some() {
                self.confirm = None;
            } else if self.modal.is_some() {
                self.leave(Leave::Dismiss, w, cx);
            } else {
                return;
            }
        } else if self.menu.is_some() && matches!(k.key.as_str(), "up" | "down" | "enter") {
            self.menu_key(&k.key, w, cx);
        } else {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }
    fn set_appearance(&mut self, value: &str, w: &mut Window, cx: &mut Cx) -> Done {
        self.save("appearance", json!(value))?;
        appearance();
        self.sync_theme(w, cx);
        Ok(())
    }

    // Root reads the component theme before Settings renders. Update both palettes
    // in the same event, including when switching back to the system appearance.
    fn sync_theme(&mut self, w: &mut Window, cx: &mut Cx) {
        let dark = match strv(&self.cfg["appearance"]) {
            "light" => false,
            "dark" => true,
            _ => matches!(
                cx.window_appearance(),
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
        if self.ui.dark != dark {
            self.ui.dark = dark;
            cx.notify();
        }
        let placeholder = Hsla::from(self.ui.quiet());
        if cx.global::<Theme>().muted_foreground != placeholder {
            Theme::global_mut(cx).muted_foreground = placeholder;
        }
    }
}

impl Render for Settings {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        self.sync_focus(w, cx);
        self.ui.next.set(0);
        self.sync_animation_preview(w, cx);
        let step = if self.page == Page::Pick {
            Some(Step::Source)
        } else {
            self.drafts.step
        };
        let layout = layout::Layout::for_window(
            w.viewport_size().width.into(),
            matches!(self.page, Page::Edit(_)) && step.is_none(),
        );
        self.follow_resize(w, cx);
        self.layout = layout;
        let padding = self.layout.padding;
        // Fixed list controls should not scroll the results when they receive focus.
        let list_header = (self.page == Page::List).then(|| self.list_header());
        self.ui.scroll = Some(self.scroll.clone());
        let body = match self.page {
            Page::List => self.anchor_rows(self.list()),
            Page::Library(tab) => self.library_page(tab),
            Page::General => self.general(),
            Page::Logs => self.history(),
            Page::Pick => self.pick(),
            Page::Detail(i) => self.detail(i),
            Page::Services => self.anchor_rows(self.services()),
            Page::Edit(i) => self.anchor_rows(self.editor(i)),
        };
        self.ui.scroll = None;
        let u = &self.ui;
        let content = div()
            .id(SharedString::from(format!("content-{:?}", self.page)))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(padding))
            .pt(px(if list_header.is_some() {
                0.
            } else if self.sections.is_empty() {
                padding
            } else {
                16.
            }))
            .pb(px(18.))
            .child(body);
        let mut main = col()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(
                self.cfg["showNotifications"] == false
                    && matches!(
                        self.page,
                        Page::List | Page::Detail(_) | Page::Edit(_) | Page::General
                    ),
                |r| {
                    r.child(
                        row()
                            .px(px(padding))
                            .py_2()
                            .bg(u.group())
                            .justify_between()
                            .child(bold("已暂停接收所有通知").text_color(u.warning()))
                            .child(u.button("恢复接收", |s, _, _| {
                                s.save("showNotifications", json!(true))
                            })),
                    )
                },
            )
            .children(list_header)
            .when_some(step, |r, step| r.child(self.step_bar(step)))
            .when(step.is_none() && !self.sections.is_empty(), |r| {
                r.child(self.section_bar())
            })
            .child(
                row()
                    .items_start()
                    .gap_0()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .min_h_0()
                            .child(content)
                            .vertical_scrollbar(&self.scroll),
                    )
                    .when(self.layout.split, |r| {
                        r.child(
                            div()
                                .id("preview-rail")
                                .h_full()
                                .overflow_y_scroll()
                                .w(px(340.))
                                .flex_none()
                                .pr(px(padding))
                                .pt_4()
                                .pb_4()
                                .child(self.effect_summary()),
                        )
                    }),
            );
        if self.pending_logs.is_some() {
            main = main.child(row().justify_center().py_2().child(u.button(
                "有新记录，点击刷新",
                |s, _, _| {
                    if let Some(logs) = s.pending_logs.take() {
                        s.apply_logs(logs);
                        if s.page == Page::Logs {
                            s.scroll.set_offset(point(px(0.), px(0.)));
                        }
                    }
                    Ok(())
                },
            )));
        }
        if let Some(step) = step {
            main = main.child(self.creation_footer(step));
        } else if let Page::Edit(i) = self.page {
            main = main.child(
                row()
                    .justify_end()
                    .px(px(padding))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(u.line())
                    .child(u.button("预览全部", |s, _, _| s.play_sample(None)))
                    .child(grow().when(self.reduced_motion, |r| {
                        r.child(u.small(if self.layout.compact {
                            "已减弱动态效果"
                        } else {
                            "已跟随系统减弱动态效果"
                        }))
                    }))
                    .child(u.button("取消", back))
                    .child(u.primary(
                        if i.is_none() {
                            "创建触发器"
                        } else {
                            "保存修改"
                        },
                        Self::commit,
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
            .capture_any_mouse_down(cx.listener(|s, _, _, cx| {
                if std::mem::take(&mut s.ui.keyboard_focus) {
                    cx.notify();
                }
            }))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "tab" && !s.ui.keyboard_focus {
                    s.ui.keyboard_focus = true;
                    cx.notify();
                }
            }))
            .capture_key_up(cx.listener(|s, e: &KeyUpEvent, w, cx| {
                if e.keystroke.key == "enter" && std::mem::take(&mut s.keys.suppress_enter) {
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    s.drag_to(e.position, w, cx)
                } else if s.drag.take().is_some() {
                    cx.notify()
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(end_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(end_drag))
            .child(self.sidebar())
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .justify_center()
                    .child(main.max_w(px(if step.is_some() {
                        640. + 2. * padding
                    } else if self.layout.split {
                        1392.
                    } else {
                        1052.
                    }))),
            );
        if let Some(modal) = self.modal {
            self.ui.scroll = Some(self.dialog_scroll.clone());
            let (panel, footer) = match modal {
                Modal::Service(t, i) => {
                    let (form, buttons) = self.service_form(t, i);
                    (form, Some(buttons))
                }
                Modal::Sounds => (self.sound_manager(), None),
            };
            self.ui.scroll = None;
            let u = &self.ui;
            root = root.child(
                u.layer().track_focus(&self.keys.dialog).child(
                    col()
                        .w(px(if modal == Modal::Sounds { 560. } else { 480. }))
                        .max_h(w.viewport_size().height - px(60.))
                        .rounded_lg()
                        .bg(u.bg())
                        .shadow_lg()
                        .child(
                            div()
                                .id("dialog")
                                .min_h_0()
                                .track_scroll(&self.dialog_scroll)
                                .overflow_y_scroll()
                                .p(px(24.))
                                .child(panel),
                        )
                        .children(footer),
                ),
            );
        }
        let u = &self.ui;
        if let Some((action, msg, cb)) = &self.confirm {
            let cb = cb.clone();
            root = root.child(
                u.layer().track_focus(&self.keys.confirmation).child(
                    col()
                        .bg(u.bg())
                        .rounded_lg()
                        .shadow_lg()
                        .p(px(24.))
                        .w(px(400.))
                        .gap_5()
                        .child(
                            row()
                                .items_start()
                                .child(icon("triangle-alert", 22.).text_color(u.danger()))
                                .child(grow().child(section_title(msg.clone()))),
                        )
                        .child(
                            row()
                                .justify_end()
                                .child(
                                    u.button("取消", |s, _, _| {
                                        s.confirm = None;
                                        Ok(())
                                    })
                                    .track_focus(&self.keys.cancel),
                                )
                                .child(u.destructive(action, move |s, w, cx| {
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
        if self.drafts.pending.is_some() {
            root = root.child(self.leave_dialog());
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
