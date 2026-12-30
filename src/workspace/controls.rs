use super::*;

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
        .line_height(px(32.))
        .flex_auto()
        .min_w_0()
}
pub(super) fn h3(t: impl Into<SharedString>) -> Div {
    bold(t).text_size(px(15.)).mt(px(24.)).mb(px(12.))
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
pub(super) fn arrow(open: bool) -> Div {
    div()
        .text_size(px(17.))
        .w(px(12.))
        .child(if open { "⌄" } else { "›" })
}
impl Ui {
    pub fn new(view: WeakEntity<Settings>) -> Self {
        Self {
            view,
            dark: false,
            next: Cell::new(0),
        }
    }
    pub fn color(&self, light: u32, dark: u32) -> Rgba {
        rgb(if self.dark { dark } else { light })
    }
    pub fn bg(&self) -> Rgba {
        self.color(0xffffff, 0x24262a)
    }
    pub fn fg(&self) -> Rgba {
        self.color(0x20242b, 0xeceff3)
    }
    pub fn group(&self) -> Rgba {
        self.color(0xf5f7fa, 0x2d3036)
    }
    pub fn quiet(&self) -> Rgba {
        self.color(0x657388, 0xabb5c5)
    }
    pub fn accent(&self) -> Rgba {
        self.color(0x1763cf, 0x8dbbff)
    }
    pub fn tint(&self) -> Rgba {
        self.color(0xe9f2ff, 0x263e5d)
    }
    pub fn hover(&self) -> Rgba {
        self.color(0xeff4fb, 0x343b45)
    }
    pub fn field(&self) -> Rgba {
        self.color(0xffffff, 0x363940)
    }
    pub fn line(&self) -> Rgba {
        self.color(0xdce2eb, 0x484e57)
    }
    pub fn ok(&self) -> Rgba {
        self.color(0x08755e, 0x80ddba)
    }
    pub fn danger(&self) -> Rgba {
        self.color(0xba3343, 0xff8888)
    }
    pub fn small(&self, t: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(12.))
            .text_color(self.quiet())
            .child(t.into())
    }
    pub fn empty(&self, t: &'static str) -> Div {
        col()
            .items_center()
            .py(px(80.))
            .gap_3()
            .text_color(self.quiet())
            .child(div().text_size(px(32.)).line_height(px(40.)).child("◎"))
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
    }
    pub fn id(&self) -> usize {
        let n = self.next.get();
        self.next.set(n + 1);
        n
    }
    pub fn click(
        &self,
        node: Div,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        let weak = self.view.clone();
        node.id(self.id())
            .cursor_pointer()
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                let _ = weak.update(cx, |s, cx| {
                    if let Err(e) = cb(s, w, cx) {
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
        self.button_base(t, cb).hover(move |x| x.bg(hover))
    }
    pub fn primary(
        &self,
        t: &'static str,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        self.button_base(t, cb)
            .px(px(16.))
            .bg(rgb(0x2064df))
            .text_color(white())
            .hover(|x| x.bg(rgb(0x1455c6)))
    }
    pub fn tool(
        &self,
        path: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        let hint = hint.into();
        let hover = self.tint();
        let color = self.accent();
        let path = path.into();
        let ink = match path.as_ref() {
            "plus" if hint.as_ref() == "新建触发器" => rgb(0xffffff),
            "plus" | "pause0" | "pause1" => color,
            _ => self.quiet(),
        };
        self.click(
            row()
                .justify_center()
                .rounded(px(7.))
                .size(px(36.))
                .text_color(self.quiet())
                .child(icon(path, 20.).text_color(ink)),
            cb,
        )
        .hover(move |x| x.bg(hover).text_color(color))
        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
    }
    pub fn switch(
        &self,
        on: bool,
        cb: impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done + 'static,
    ) -> Stateful<Div> {
        self.click(
            row()
                .w(px(38.))
                .h(px(22.))
                .p(px(2.))
                .rounded_full()
                .bg(if on {
                    rgb(0x2675ed)
                } else {
                    self.color(0xadb5c1, 0x697282)
                })
                .when(on, |r| r.justify_end())
                .child(div().size(px(18.)).rounded_full().bg(white())),
            cb,
        )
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
        let selected = selected.to_owned();
        let choose: Rc<Choice> = Rc::new(cb);
        self.click(
            row()
                .gap_1()
                .px(px(10.))
                .h(px(36.))
                .rounded(px(7.))
                .border_1()
                .border_color(self.line())
                .bg(self.field())
                .child(grow().truncate().child(display))
                .child("⌄"),
            move |s, w, cx| {
                let search = options.len() > 10;
                let index = options.iter().position(|x| x.0 == selected).unwrap_or(0);
                let scroll = ScrollHandle::new();
                scroll.scroll_to_item(index);
                s.menu = Some(Menu {
                    at: w.mouse_position(),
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
            },
        )
    }
    pub fn symbol(&self, t: usize, n: usize, size: f32) -> Div {
        let (bg, fg) = if n % 3 == 2 {
            (0xe0f6f3, 0x127361)
        } else if n % 2 == 1 {
            (0xfff1e7, 0xbf541b)
        } else {
            (0xeef4ff, 0x1861cb)
        };
        row()
            .justify_center()
            .size(px(size))
            .rounded(px(7.))
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .child(icon(format!("source{t}"), size * 0.53).text_color(rgb(fg)))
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
        let state = cx.new(|cx| {
            let mut input = InputState::new(w, cx)
                .placeholder(hint.to_string())
                .masked(path == "/form/password");
            if path == "/payload" {
                input = input.multi_line(true).rows(7)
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
                    if matches!(key.as_str(), "/form/start" | "/form/end") {
                        s.stop_playback()
                    }
                }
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
                    Some(Modal::Service(kind, index)) => s.commit_service(kind, index),
                    _ if key == "/form/rename" && s.page == Page::Library(MediaTab::Animations) => {
                        s.rename_animation()
                    }
                    _ if key == "/form/rename" => s.rename_sound(),
                    _ => return,
                };
                if let Err(e) = result {
                    s.note(e);
                }
                cx.notify();
            }
        })
        .detach();
        self.inputs.insert(path.to_string(), state);
    }
    pub(super) fn input(&self, path: &str) -> Div {
        let multi = path == "/payload";
        div()
            .min_w_0()
            .w_full()
            .when(
                path == "/search" || path == "/form/rename" || path.starts_with("/d/fields/"),
                |r| r.flex_1(),
            )
            .h(px(if multi { 180. } else { 36. }))
            .bg(if path == "/search" {
                self.ui.group()
            } else {
                self.ui.field()
            })
            .border_1()
            .border_color(if path == "/search" {
                self.ui.group()
            } else {
                self.ui.line()
            })
            .rounded(px(7.))
            .flex()
            .items_center()
            .px(px(2.))
            .child(
                Input::new(&self.inputs[path])
                    .appearance(false)
                    .w_full()
                    .when(multi, |i| i.h_full().font_family("Menlo")),
            )
    }
    pub(super) fn labeled(&self, title: &'static str, path: &str) -> Div {
        col()
            .gap_2()
            .mt(px(12.))
            .child(title)
            .child(self.input(path).flex_none())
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
            self.focus.focus(w);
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
                        .child(grow().truncate().child(v.clone()))
                        .when(k == &m.selected, |r| r.child("✓")),
                    move |s, w, cx| {
                        s.menu = None;
                        s.focus.focus(w);
                        cb(s, value.clone(), w, cx)
                    },
                )
                .hover(move |r| r.bg(hover)),
            );
        }
        u.click(
            div().absolute().inset_0().occlude().child(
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
            ),
            |s, w, _| {
                s.menu = None;
                s.focus.focus(w);
                Ok(())
            },
        )
        .cursor_default()
    }
}
