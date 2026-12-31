use super::*;

// Light and dark ink must stay readable on the grouped, selected and hovered surfaces.
type Pair = (u32, u32);
const QUIET: Pair = (0x53647b, 0xbecada);
const ACCENT: Pair = (0x155bc3, 0x9bc6ff);
const POSITIVE: Pair = (0x067052, 0x86e0c7);
const WARNING: Pair = (0x8c4b00, 0xffca83);
const DANGER: Pair = (0xb92f40, 0xff9ca5);
const TINT: Pair = (0xe2edff, 0x304661);
const HOVER: Pair = (0xecf2fa, 0x343d49);
const FIELD: Pair = (0xffffff, 0x363940);
const GROUP: Pair = (0xf5f7fa, 0x2d3036);
const TRACK: Pair = (0x737f91, 0x8592a4);
const TRACK_HOVER: Pair = (0x606f84, 0x8295b2);
const TRACK_DOWN: Pair = (0x53647b, 0x7892b6);
const BASE: Pair = (0xffffff, 0x24262a);
const PRIMARY: u32 = 0x2064df;
const PRIMARY_HOVER: u32 = 0x1455c6;
const PRIMARY_DOWN: u32 = 0x1248a6;

pub(super) type Callback = dyn Fn(&mut Settings, &mut Window, &mut Cx) -> Done;
type Choice = dyn Fn(&mut Settings, String, &mut Window, &mut Cx) -> Done;
pub(super) struct Menu {
    at: Point<Pixels>,
    options: Vec<(String, String)>,
    selected: String,
    index: usize,
    search: bool,
    choose: Rc<Choice>,
    scroll: ScrollHandle,
}
pub(super) struct Ui {
    pub scroll: Option<ScrollHandle>,
    pub focused_input: Option<String>,
    pub keyboard_focus: bool,
    pub dark: bool,
    pub view: WeakEntity<Settings>,
    pub next: Cell<usize>,
}
pub(super) fn row() -> Div {
    div().flex().items_center().gap(px(12.)).flex_shrink_0()
}
pub(super) fn col() -> Div {
    div().flex().flex_col().min_w_0().flex_shrink_0()
}
pub(super) fn grow() -> Div {
    div().min_w_0().flex_1()
}
pub(super) fn bold(t: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(t.into())
}
pub(super) fn h2(t: impl Into<SharedString>) -> Div {
    bold(t)
        .text_size(px(22.))
        .line_height(px(30.))
        .flex_auto()
        .min_w_0()
}
pub(super) fn h3(t: impl Into<SharedString>) -> Div {
    section_title(t).mt(px(22.)).mb(px(10.))
}
pub(super) fn section_title(t: impl Into<SharedString>) -> Div {
    bold(t).text_size(px(16.)).line_height(px(24.))
}
pub(super) fn icon(path: impl Into<SharedString>, n: f32) -> Svg {
    svg()
        .path(path)
        .text_color(rgb(0xffffff))
        .size(px(n))
        .flex_shrink_0()
}
pub(super) fn logo() -> Img {
    img(ImageSource::Resource(Resource::Embedded("icon.png".into())))
        .size(px(40.))
        .flex_shrink_0()
}
pub(super) fn opts(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}
impl Ui {
    pub fn arrow(&self, open: bool) -> Svg {
        icon(
            if open {
                "chevron-down"
            } else {
                "chevron-right"
            },
            16.,
        )
        .text_color(self.quiet())
    }
    fn tone(&self, colors: Pair) -> Rgba {
        self.color(colors.0, colors.1)
    }
    pub fn selected(&self) -> Rgba {
        rgb(PRIMARY)
    }
    pub fn warning(&self) -> Rgba {
        self.tone(WARNING)
    }
    pub fn new(view: WeakEntity<Settings>) -> Self {
        Self {
            view,
            dark: false,
            next: Cell::new(0),
            scroll: None,
            focused_input: None,
            keyboard_focus: false,
        }
    }
    pub fn color(&self, light: u32, dark: u32) -> Rgba {
        rgb(if self.dark { dark } else { light })
    }
    pub fn bg(&self) -> Rgba {
        self.tone(BASE)
    }
    pub fn fg(&self) -> Rgba {
        self.color(0x20242b, 0xeceff3)
    }
    pub fn group(&self) -> Rgba {
        self.tone(GROUP)
    }
    pub fn quiet(&self) -> Rgba {
        self.tone(QUIET)
    }
    pub fn accent(&self) -> Rgba {
        self.tone(ACCENT)
    }
    pub fn tint(&self) -> Rgba {
        self.tone(TINT)
    }
    pub fn hover(&self) -> Rgba {
        self.tone(HOVER)
    }
    pub fn field(&self) -> Rgba {
        self.tone(FIELD)
    }
    pub fn line(&self) -> Rgba {
        self.color(0xc9d3e0, 0x57606d)
    }
    pub fn ok(&self) -> Rgba {
        self.tone(POSITIVE)
    }
    pub fn danger(&self) -> Rgba {
        self.tone(DANGER)
    }
    pub fn status_color(&self, status: &str) -> Rgba {
        match status {
            "运行中" | "监听中" | "已订阅" => self.ok(),
            "" | "已关闭" | "等待触发器" => self.quiet(),
            "连接中" | "等待服务" | "服务已停用" => self.warning(),
            _ => self.danger(),
        }
    }
    pub fn small(&self, t: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(self.quiet())
            .child(t.into())
    }
    pub fn empty(&self, t: &'static str) -> Div {
        col()
            .items_center()
            .py(px(48.))
            .gap_3()
            .text_color(self.quiet())
            .child(icon("inbox", 32.).text_color(self.quiet()))
            .child(t)
    }
    pub fn panel(&self) -> Div {
        col().bg(self.group()).rounded_lg().px(px(16.)).py(px(14.))
    }
    pub fn layer(&self) -> Stateful<Div> {
        div()
            .id(self.id())
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgba(0x00000055))
            .occlude()
            // Children handle focus first. The backdrop is a Tab scope, not a focus target.
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
    }
    pub fn id(&self) -> usize {
        let n = self.next.get();
        self.next.set(n + 1);
        n
    }
    pub fn ring(&self) -> Vec<BoxShadow> {
        // GPUI paints shadows across the entire control. Mask the center and
        // leave a 1px gap so the outline stays visible even on primary buttons.
        let layer = |color: Rgba, spread| BoxShadow {
            color: color.into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(spread),
        };
        vec![layer(self.accent(), 3.), layer(self.bg(), 1.)]
    }
    pub fn tab_control(&self, node: Div) -> Stateful<Div> {
        self.reveal(node)
            .id(self.id())
            .tab_index(0)
            .when(self.keyboard_focus, |node| {
                node.focus(|r| r.shadow(self.ring()))
            })
    }
    pub fn click(
        &self,
        node: Div,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        let weak = self.view.clone();
        self.tab_control(node)
            .cursor_pointer()
            .on_click(move |event, w, cx| {
                cx.stop_propagation();
                let _ = weak.update(cx, |s, cx| {
                    s.keys.click_at = event.position();
                    if let Err(e) = cb(s, w, cx)
                        && !s.drafts.error.as_ref().is_some_and(|(_, msg, _)| *msg == e)
                    {
                        s.note(e)
                    }
                    cx.notify();
                });
            })
    }
    fn button_base(
        &self,
        t: impl Into<SharedString>,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        self.click(
            row()
                .justify_center()
                .px(px(12.))
                .h(px(36.))
                .rounded(px(7.))
                .bg(self.group())
                .text_color(self.accent())
                .child(t.into()),
            cb,
        )
    }
    pub fn button(
        &self,
        t: impl Into<SharedString>,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        let hover = self.tint();
        let active = self.color(0xcddff9, 0x3a5272);
        self.button_base(t, cb)
            .hover(move |x| x.bg(hover))
            .active(move |r| r.bg(active))
    }
    pub fn add_trigger(&self) -> Stateful<Div> {
        self.click(
            row()
                .justify_center()
                .size(px(36.))
                .rounded(px(7.))
                .bg(self.selected())
                .child(icon("plus", 20.)),
            |s, w, cx| {
                s.navigate(Page::Pick, w, cx);
                Ok(())
            },
        )
        .hover(|r| r.bg(rgb(PRIMARY_HOVER)))
        .active(|r| r.bg(rgb(PRIMARY_DOWN)))
        .tooltip(|w, cx| Tooltip::new("新建触发器").build(w, cx))
    }
    pub fn primary(
        &self,
        t: &'static str,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        self.button_base(t, cb)
            .px(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .bg(self.selected())
            .text_color(white())
            .hover(|x| x.bg(rgb(PRIMARY_HOVER)))
            .active(|x| x.bg(rgb(PRIMARY_DOWN)))
    }
    pub fn destructive(
        &self,
        t: &'static str,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        self.button_base(t, cb)
            .px_4()
            .font_weight(FontWeight::MEDIUM)
            .bg(rgb(DANGER.0))
            .text_color(white())
            .hover(|r| r.bg(rgb(0xa42739)))
            .active(|r| r.bg(rgb(0x851e30)))
    }
    pub fn tool(
        &self,
        path: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        let hint = hint.into();
        let path = path.into();
        let danger = path.as_ref() == "trash";
        let hover = if danger {
            self.color(0xffe8eb, 0x542f3a)
        } else {
            self.tint()
        };
        let pressed = if danger {
            self.color(0xffd7dd, 0x60313b)
        } else {
            self.color(0xcddff9, 0x3a5272)
        };
        let ink = match path.as_ref() {
            "plus" | "pause0" | "pause1" | "square" => self.accent(),
            "trash" => self.danger(),
            _ => self.quiet(),
        };
        self.click(
            row()
                .justify_center()
                .rounded(px(7.))
                .size(px(36.))
                .text_color(self.quiet())
                .child(icon(path, 18.).text_color(ink)),
            cb,
        )
        .hover(move |x| x.bg(hover))
        .active(move |x| x.bg(pressed))
        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
    }
    pub fn switch_track(&self, on: bool) -> Div {
        row()
            .w(px(38.))
            .h(px(22.))
            .p(px(2.))
            .rounded_full()
            .bg(if on {
                self.selected()
            } else {
                self.tone(TRACK)
            })
            .when(on, |r| r.justify_end())
            .child(div().size(px(18.)).rounded_full().bg(white()).shadow_sm())
    }
    pub fn switch(
        &self,
        on: bool,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        let (hover, pressed) = if on {
            (rgb(PRIMARY_HOVER), rgb(PRIMARY_DOWN))
        } else {
            (self.tone(TRACK_HOVER), self.tone(TRACK_DOWN))
        };
        self.click(self.switch_track(on), cb)
            .hover(move |r| r.bg(hover))
            .active(move |r| r.bg(pressed))
    }
    pub fn select(
        &self,
        selected: &str,
        options: Vec<(String, String)>,
        cb: impl Fn(&mut Settings, String, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        let display = options
            .iter()
            .find(|(k, _)| k == selected)
            .map(|x| x.1.clone())
            .unwrap_or_else(|| selected.to_string());
        self.dropdown(
            row()
                .gap_1()
                .px(px(10.))
                .h(px(36.))
                .rounded(px(7.))
                .border_1()
                .border_color(self.line())
                .bg(self.field())
                .child(grow().truncate().child(display))
                .child(icon("chevron-down", 15.).text_color(self.quiet())),
            selected,
            options,
            Rc::new(cb),
        )
        .hover(|r| r.border_color(self.accent()).bg(self.hover()))
    }
    pub fn more(
        &self,
        options: Vec<(String, String)>,
        cb: impl Fn(&mut Settings, String, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        let hover = self.tint();
        self.dropdown(
            row()
                .size(px(36.))
                .rounded_md()
                .justify_center()
                .text_color(self.accent())
                .child(icon("ellipsis", 20.).text_color(self.accent())),
            "",
            options,
            Rc::new(cb),
        )
        .hover(move |r| r.bg(hover))
        .tooltip(|w, cx| Tooltip::new("更多操作").build(w, cx))
    }
    fn dropdown(
        &self,
        node: Div,
        selected: &str,
        options: Vec<(String, String)>,
        choose: Rc<Choice>,
    ) -> Stateful<Div> {
        let selected = selected.to_owned();
        self.click(node, move |s, w, cx| {
            let search = options.len() > 10;
            let index = options.iter().position(|x| x.0 == selected).unwrap_or(0);
            let scroll = ScrollHandle::new();
            scroll.scroll_to_item(index);
            s.keys.menu_origin = w.focused(cx);
            s.menu = Some(Menu {
                at: s.keys.click_at,
                options: options.clone(),
                selected: selected.clone(),
                index,
                search,
                choose: choose.clone(),
                scroll,
            });
            s.data["query"] = json!("");
            if search {
                s.bind("/query", "搜索", w, cx);
                s.inputs["/query"].update(cx, |i, cx| i.focus(w, cx))
            } else {
                s.focus.focus(w)
            }
            Ok(())
        })
    }
    pub fn symbol(&self, t: usize, size: f32) -> Div {
        let (bg, fg) = match t {
            1 => (
                self.color(0xe3f5f1, 0x1e443f),
                self.color(0x08705d, 0x76decb),
            ),
            2 => (
                self.color(0xffefe4, 0x523525),
                self.color(0xa34410, 0xffb487),
            ),
            3 => (
                self.color(0xeeeafd, 0x413858),
                self.color(0x6746aa, 0xcbb6ff),
            ),
            _ => (self.color(0xe8f1ff, 0x253f61), self.accent()),
        };
        row()
            .justify_center()
            .size(px(size))
            .rounded(px(7.))
            .bg(bg)
            .child(
                icon(
                    format!("source{t}"),
                    size * match t {
                        0 => 0.50, // The globe fills more of its bounds than the open radio arcs.
                        1 => 0.56,
                        _ => 0.53,
                    },
                )
                .text_color(fg),
            )
    }
}
impl Settings {
    pub(super) fn bind(&mut self, path: &str, hint: &str, w: &mut Window, cx: &mut Cx) {
        let initial = self.data.pointer(path).cloned().unwrap_or_default();
        let text = if initial.is_number() {
            initial.to_string()
        } else {
            strv(&initial).to_owned()
        };
        let body = self.multiline_body(path);
        let state = cx.new(|cx| {
            let mut input = InputState::new(w, cx)
                .placeholder(hint.to_string())
                .masked(path == "/form/password");
            if path == "/payload" {
                input = input.multi_line(true).rows(5)
            } else if body {
                input = input.multi_line(true).rows(3)
            }
            input.default_value(text)
        });
        let key = path.to_owned();
        cx.subscribe_in(&state, w, move |s, input, event, w, cx| {
            if s.inputs.get(&key) != Some(input) {
                return;
            }
            let text = input.read(cx).value().to_string();
            if matches!(event, InputEvent::Change) {
                if s.drafts
                    .error
                    .as_ref()
                    .is_some_and(|(path, _, _)| path == &key)
                {
                    s.drafts.error = None;
                }
                if key == "/query"
                    && let Some(m) = s.menu.as_mut()
                {
                    m.index = 0;
                    m.scroll.scroll_to_item(0)
                }
                if let Some(spec) = effects::range_for(&key) {
                    if let Ok(n) = text.parse::<f64>()
                        && n.is_finite()
                    {
                        s.set_range(spec, n)
                    }
                } else if let Some(v) = s.data.pointer_mut(&key) {
                    *v = json!(text);
                    if key == "/search" {
                        s.scroll.set_offset(point(px(0.), px(0.)));
                    }
                    if matches!(key.as_str(), "/payload" | "/origin") {
                        s.result.clear();
                    }
                    if matches!(key.as_str(), "/form/start" | "/form/end") {
                        s.stop_playback()
                    }
                }
                if key.starts_with("/d/") && !s.drafts.inline.is_empty() {
                    s.refresh_errors(None, false);
                }
                cx.notify();
            } else if matches!(event, InputEvent::Blur)
                && key.starts_with("/d/")
                && effects::range_for(&key).is_none()
            {
                s.refresh_errors(Some(&key), false);
                cx.notify();
            } else if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. })
                && effects::range_for(&key).is_some()
            {
                let v = s.data.pointer(&key).unwrap().to_string();
                if text != v {
                    input.update(cx, |i, cx| i.set_value(v, w, cx))
                }
            } else if matches!(event, InputEvent::PressEnter { .. }) && key.starts_with("/form/") {
                let result = match s.modal {
                    Some(Modal::Service(kind, index)) => s.submit_service(kind, index, w, cx),
                    _ if key == "/form/rename" && s.page == Page::Library(MediaTab::Animations) => {
                        s.rename_animation()
                    }
                    _ if key == "/form/rename" => s.rename_sound(cx),
                    _ => return,
                };
                if let Err(e) = result
                    && s.drafts.error.is_none()
                {
                    s.note(e);
                }
                cx.notify();
            }
        })
        .detach();
        self.inputs.insert(path.to_string(), state);
    }
    fn multiline_body(&self, path: &str) -> bool {
        path == "/d/body"
            && (self.drafts.step.is_some()
                || self
                    .drafts
                    .editor
                    .as_ref()
                    .is_some_and(|d| strv(&d["body"]).contains('\n')))
    }

    pub(super) fn input(&self, path: &str) -> Div {
        let multi = path == "/payload";
        let body = self.multiline_body(path);
        let invalid = self
            .drafts
            .error
            .as_ref()
            .is_some_and(|(key, _, _)| key == path)
            || self.drafts.inline.contains_key(path);
        let focused = self.ui.focused_input.as_deref() == Some(path);
        self.ui.reveal(
            div()
                .min_w_0()
                .w_full()
                .when(
                    path == "/search" || path == "/form/rename" || path.starts_with("/d/fields/"),
                    |r| r.flex_1(),
                )
                .h(px(if multi {
                    132.
                } else if body {
                    100.
                } else {
                    36.
                }))
                .bg(if path == "/search" {
                    self.ui.group()
                } else {
                    self.ui.field()
                })
                .border_1()
                .border_color(if invalid {
                    self.ui.danger()
                } else if focused {
                    self.ui.accent()
                } else if path == "/search" {
                    self.ui.group()
                } else {
                    self.ui.line()
                })
                .when(!invalid && !focused, |r| {
                    r.hover(|h| h.border_color(self.ui.accent()))
                })
                .rounded(px(6.))
                .flex()
                .items_center()
                .px(px(2.))
                .when(path == "/search", |r| {
                    r.pl_3()
                        .child(icon("search", 16.).text_color(self.ui.quiet()))
                })
                .child(
                    Input::new(&self.inputs[path])
                        .appearance(false)
                        .w_full()
                        .when(body, |i| i.h_full())
                        .when(multi, |i| {
                            i.h_full().font_family(crate::platform::MONOSPACE)
                        }),
                )
                .when(focused, |r| {
                    let color = if invalid {
                        self.ui.danger()
                    } else {
                        self.ui.accent()
                    };
                    r.shadow(vec![BoxShadow {
                        color: Rgba { a: 0.22, ..color }.into(),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(2.),
                    }])
                }),
        )
    }
    pub(super) fn labeled(&self, title: &'static str, path: &str) -> Div {
        let item = self.form_input(title, false, path);
        if self.drafts.step.is_some() && path.starts_with("/d/cfg/") {
            return item.child(self.ui.small(if path.ends_with("title") {
                "留空时使用触发器名称。"
            } else {
                "留空时使用通知正文。"
            }));
        }
        item.mt_4()
    }
    pub(super) fn reset_input(&mut self, path: &str, text: String, w: &mut Window, cx: &mut Cx) {
        if let Some(v) = self.data.pointer_mut(path) {
            *v = json!(text)
        }
        self.inputs[path].update(cx, |input, cx| input.set_value(text, w, cx))
    }
    fn filtered<'a>(&self, m: &'a Menu) -> Vec<&'a (String, String)> {
        let q = strv(&self.data["query"]).to_lowercase();
        m.options
            .iter()
            .filter(|(k, v)| v.to_lowercase().contains(&q) || k.to_lowercase().contains(&q))
            .collect()
    }
    pub(super) fn menu_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) {
        let Some(mut m) = self.menu.take() else {
            return;
        };
        let list = self.filtered(&m);
        if key == "enter"
            && let Some((k, _)) = list.get(m.index)
        {
            self.restore_menu(w);
            if let Err(e) = (m.choose)(self, k.clone(), w, cx) {
                self.note(e)
            }
            return;
        }
        m.index = if key == "up" {
            m.index.saturating_sub(1)
        } else {
            (m.index + 1).min(list.len().saturating_sub(1))
        };
        m.scroll.scroll_to_item(m.index);
        self.menu = Some(m);
    }
    pub(super) fn menu_view(&self, m: &Menu, w: &Window) -> Stateful<Div> {
        let u = &self.ui;
        let size = w.viewport_size();
        let width = if m.search { 300. } else { 205. };
        let left = (m.at.x - px(60.))
            .min(size.width - px(width + 10.))
            .max(px(10.));
        let height = (m.options.len().min(8) * 34 + 14 + if m.search { 44 } else { 0 }) as f32;
        let top = m.at.y.min(size.height - px(height + 10.)).max(px(10.));
        let mut list = col()
            .id("choices")
            .track_scroll(&m.scroll)
            .max_h(px(272.))
            .overflow_y_scroll();
        for (i, (k, v)) in self.filtered(m).into_iter().enumerate() {
            let value = k.clone();
            let cb = m.choose.clone();
            let hover = u.tint();
            list = list.child(
                u.click(
                    row()
                        .h(px(34.))
                        .px_2()
                        .rounded_md()
                        .when(m.index == i, |r| r.bg(u.hover()))
                        .when(k == &m.selected, |r| r.text_color(u.accent()))
                        .when(k == "asset-delete", |r| r.text_color(u.danger()))
                        .child(grow().truncate().child(v.clone()))
                        .when(k == &m.selected, |r| {
                            r.child(icon("check", 16.).text_color(u.accent()))
                        }),
                    move |s, w, cx| {
                        s.restore_menu(w);
                        cb(s, value.clone(), w, cx)
                    },
                )
                .tab_stop(false)
                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                .hover(move |r| r.bg(hover)),
            );
        }
        // The full-window dismiss target must not acquire a button's focus ring.
        let view = u.view.clone();
        div()
            .id("menu-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .cursor_default()
            .child(
                col()
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(px(width))
                    .p(px(6.))
                    .bg(u.bg())
                    .shadow_lg()
                    .rounded_lg()
                    .border_1()
                    .border_color(u.line())
                    .when(m.search, |r| {
                        r.child(self.input("/query").flex_none().mb_1())
                    })
                    .child(list)
                    .id("menu-panel")
                    .on_click(|_, _, cx| cx.stop_propagation()),
            )
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |s, cx| {
                    s.restore_menu(w);
                    cx.notify();
                });
            })
    }
}

#[cfg(test)]
mod palette_tests {
    use super::{
        ACCENT, BASE, DANGER, FIELD, GROUP, HOVER, POSITIVE, PRIMARY, PRIMARY_DOWN, PRIMARY_HOVER,
        QUIET, TINT, TRACK, TRACK_DOWN, TRACK_HOVER, WARNING,
    };

    fn check(ink: u32, surface: u32, minimum: f64) {
        // WCAG relative luminance, with sRGB channels converted to linear light.
        let luminance = |rgb: u32| {
            let channel = |shift: u32| {
                let c = f64::from((rgb >> shift) & 255) / 255.;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        };
        let (a, b) = (luminance(ink), luminance(surface));
        let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(
            ratio >= minimum,
            "#{ink:06x} on #{surface:06x}: {ratio:.2}:1"
        );
    }

    #[test]
    fn text_and_switch_contrast_in_both_themes() {
        for surface in [BASE, GROUP, FIELD, TINT, HOVER] {
            for ink in [QUIET, ACCENT, POSITIVE, WARNING, DANGER] {
                check(ink.0, surface.0, 4.5);
                check(ink.1, surface.1, 4.5);
            }
            for track in [TRACK, TRACK_HOVER, TRACK_DOWN] {
                check(track.0, surface.0, 3.);
                check(track.1, surface.1, 3.);
            }
        }
    }

    #[test]
    fn switch_thumb_stays_visible_during_pointer_interaction() {
        for track in [TRACK, TRACK_HOVER, TRACK_DOWN] {
            check(0xffffff, track.0, 3.);
            check(0xffffff, track.1, 3.);
        }
    }

    #[test]
    fn filled_button_text_contrast() {
        for fill in [PRIMARY, PRIMARY_HOVER, PRIMARY_DOWN, DANGER.0] {
            check(0xffffff, fill, 4.5);
        }
    }
}
