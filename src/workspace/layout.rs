use super::*;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub compact: bool,
    pub split: bool,
    pub sidebar: f32,
    pub padding: f32,
}

impl Layout {
    pub fn for_window(width: f32, editor: bool) -> Self {
        // A wider window must never leave less space for the same form.
        let room = ((width - 800.) / 100.).clamp(0., 1.);
        let sidebar = 156. + 20. * room;
        let padding = 18. + 8. * room;
        let available = width - sidebar - 2. * padding;
        let split = editor && available >= 1080.;
        Self {
            compact: available < 700.,
            split,
            sidebar,
            padding,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct RowAnchor {
    width: Pixels,
    index: usize,
    top: Pixels,
    count: usize,
}

impl RowAnchor {
    fn visible(rows: &[Bounds<Pixels>], viewport: Bounds<Pixels>) -> Option<Self> {
        let index = rows.iter().position(|row| row.bottom() > viewport.top())?;
        Some(Self {
            width: viewport.size.width,
            index,
            top: rows[index].top() - viewport.top(),
            count: rows.len(),
        })
    }

    fn correction(self, rows: &[Bounds<Pixels>], viewport: Bounds<Pixels>) -> Pixels {
        if self.width == viewport.size.width || self.count != rows.len() {
            return px(0.);
        }
        self.top - (rows[self.index].top() - viewport.top())
    }
}

pub(super) struct Section {
    name: &'static str,
    pending: Cell<bool>,
    focus: FocusHandle,
}

impl Settings {
    // Wrapped metadata can change the height of every row above the viewport.
    pub(super) fn anchor_rows(&self, list: Div) -> Div {
        let scroll = self.scroll.clone();
        let anchor = self.row_anchor.clone();
        let inline_summary =
            matches!(self.page, Page::Edit(_)) && self.drafts.step.is_none() && !self.layout.split;
        list.on_children_prepainted(move |rows, w, _| {
            // The editor summary moves into a separate rail in wide windows.
            let rows = &rows[..rows.len().saturating_sub(usize::from(inline_summary))];
            let viewport = scroll.bounds();
            if scroll.offset().y >= px(0.) {
                anchor.set(None);
                return;
            }
            if let Some(previous) = anchor.get() {
                let change = previous.correction(rows, viewport);
                if change != px(0.) {
                    scroll.set_offset(scroll.offset() + point(px(0.), change));
                    anchor.set(Some(RowAnchor {
                        width: viewport.size.width,
                        ..previous
                    }));
                    w.request_animation_frame();
                    return;
                }
            }
            anchor.set(RowAnchor::visible(rows, viewport));
        })
    }

    pub(super) fn init_sections(&mut self, cx: &mut Cx) {
        let names: &[&str] = match self.page {
            Page::Edit(_) => &["基本信息", "输入参数", "通知内容", "通知效果"],
            Page::Detail(_) => &["接入信息", "模拟触发", "调用记录"],
            _ => &[],
        };
        let effects: &[&str] = if matches!(self.page, Page::Edit(_)) {
            &EFFECTS
        } else {
            &[]
        };
        self.sections = names
            .iter()
            .chain(effects)
            .map(|&name| Section {
                name,
                pending: Cell::new(false),
                focus: cx.focus_handle(),
            })
            .collect();
    }

    pub(super) fn mark(&self, name: &'static str, node: Div) -> Stateful<Div> {
        let section = self.sections.iter().find(|s| s.name == name).unwrap();
        node.id(name)
            .track_focus(&section.focus)
            .when(section.pending.replace(false), |node| {
                // An accordion above this section may collapse in the same event.
                // Measure the new layout, not the preceding frame's anchor.
                let scroll = self.scroll.clone();
                node.child(
                    canvas(
                        move |bounds, w, _| {
                            let viewport = scroll.bounds();
                            let mut delta = viewport.top() - bounds.top();
                            if EFFECTS.contains(&name) {
                                // Reveal the first controls without moving an already visible group.
                                let reveal = bounds.size.height.min(viewport.size.height * 0.75);
                                delta = delta
                                    .max(px(0.))
                                    .min(viewport.bottom() - bounds.top() - reveal);
                            }
                            let y = scroll.offset().y + delta;
                            scroll.set_offset(point(
                                px(0.),
                                y.clamp(-scroll.max_offset().height, px(0.)),
                            ));
                            w.request_animation_frame();
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }

    pub(super) fn jump(&self, name: &str, w: &mut Window, cx: &mut Cx) {
        let Some(section) = self.sections.iter().find(|s| s.name == name) else {
            return;
        };
        // Effect disclosures keep keyboard focus on the button that opened them.
        if !EFFECTS.contains(&name) {
            section.focus.focus(w);
        }
        section.pending.set(true);
        cx.notify();
    }

    pub(super) fn step_bar(&self, step: Step) -> Div {
        let u = &self.ui;
        let mut bar = row()
            .px(px(self.layout.padding))
            .py_2()
            .border_b_1()
            .border_color(u.line())
            .min_h(px(60.))
            .child(h2("新增触发器"));
        for (i, label) in ["触发方式", "基本配置", "通知效果"].into_iter().enumerate() {
            let current = i == step as usize;
            let done = i < step as usize;
            if i > 0 {
                bar = bar.child(div().w(px(24.)).h(px(1.)).bg(u.line()));
            }
            bar = bar.child(
                row()
                    .gap_2()
                    .text_color(if current { u.accent() } else { u.quiet() })
                    .child(
                        row()
                            .size(px(22.))
                            .justify_center()
                            .rounded_full()
                            .bg(if current {
                                u.selected()
                            } else if done {
                                u.tint()
                            } else {
                                u.group()
                            })
                            .when(current, |r| r.text_color(rgb(0xffffff)))
                            .when(done, |r| r.child(icon("check", 14.).text_color(u.accent())))
                            .when(!done, |r| r.child((i + 1).to_string())),
                    )
                    .child(label)
                    .when(current, |r| r.font_weight(FontWeight::SEMIBOLD)),
            );
        }
        bar
    }

    pub(super) fn section_bar(&self) -> Div {
        let u = &self.ui;
        let nested = matches!(self.page, Page::Edit(_) | Page::Detail(_));
        let mut bar = row()
            .gap_1()
            .px(px(self.layout.padding))
            .py_2()
            .border_b_1()
            .border_color(u.line())
            .when(nested, |bar| {
                bar.child(
                    u.tool("chevron-left", "返回我的触发器", back)
                        .ml(-px(8.))
                        .size(px(30.)),
                )
                .child(div().w(px(1.)).h(px(16.)).mx_2().bg(u.line()))
            });
        for section in &self.sections {
            let name = section.name;
            if name == "模拟触发"
                && matches!(self.page, Page::Detail(i) if kind(&self.cfg["hooks"][i]) == 3)
            {
                continue;
            }
            if EFFECTS.contains(&name) || (name == "输入参数" && kind(&self.data["d"]) == 3) {
                continue;
            }
            bar = bar.child(
                u.button(name, move |s, w, cx| {
                    match name {
                        "输入参数" => {
                            s.expanded.remove("fields-hidden");
                        }
                        "模拟触发" => {
                            s.expanded.insert("simulate".into());
                        }
                        "调用记录" => {
                            s.expanded.insert("recent".into());
                        }
                        _ => {}
                    }
                    s.jump(name, w, cx);
                    Ok(())
                })
                .bg(u.bg())
                .when(nested, |r| r.text_color(u.quiet()).text_size(px(13.)))
                .h(px(30.))
                .px_2(),
            );
        }
        bar
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Layout, RowAnchor, point, px, size};
    #[test]
    fn resizing_preserves_the_first_visible_row_not_its_pixel_offset() {
        let bounds =
            |width, y, height| Bounds::new(point(px(0.), px(y)), size(px(width), px(height)));
        let rows = [bounds(800., -100., 80.), bounds(800., -20., 80.)];
        let anchor = RowAnchor::visible(&rows, bounds(800., 0., 400.)).unwrap();
        let wrapped = [bounds(700., -100., 120.), bounds(700., 20., 120.)];
        assert_eq!(
            anchor.correction(&wrapped, bounds(700., 0., 400.)),
            px(-40.)
        );
        assert_eq!(anchor.correction(&wrapped, bounds(800., 0., 400.)), px(0.));
        assert_eq!(
            anchor.correction(&wrapped[..1], bounds(700., 0., 400.)),
            px(0.)
        );
    }
    #[test]
    fn content_width_does_not_jump_at_sidebar_breakpoint() {
        let mut previous = 0.;
        for width in 800..=928 {
            let layout = Layout::for_window(width as f32, false);
            let available = width as f32 - layout.sidebar - 2. * layout.padding;
            assert!(available >= previous);
            previous = available;
        }
    }
    #[test]
    fn breakpoints_leave_room_for_editing() {
        for width in [
            800., 850., 851., 900., 927., 928., 966., 1100., 1307., 1308., 1440., 1920.,
        ] {
            let l = Layout::for_window(width, true);
            let form = width - l.sidebar - 2. * l.padding - if l.split { 340. } else { 0. };
            assert!(form >= 608.);
            assert_eq!(l.compact, form < 700.);
            assert_eq!(l.split, width >= 1308.);
            assert!(!Layout::for_window(width, false).split);
        }
    }
}
