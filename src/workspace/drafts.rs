use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Leave {
    Go(Page),
    Dismiss,
    Close,
    Quit,
}

#[derive(Default)]
pub(super) struct Drafts {
    pub step: Option<Step>,
    pub source: usize,
    pub submitting: bool,
    pub inline: std::collections::HashMap<String, String>,
    pub editor: Option<Value>,
    pub service: Option<Value>,
    pub pending: Option<Leave>,
    focus: Option<FocusHandle>,
    pub error: Option<(String, String, ScrollAnchor)>,
}

impl Drafts {
    pub(super) fn can_commit_editor(&self) -> bool {
        matches!(self.step, None | Some(Step::Effects))
    }

    fn dirty(&self, data: &Value, target: Leave) -> bool {
        if self
            .service
            .as_ref()
            .is_some_and(|saved| *saved != data["form"])
        {
            return true;
        }
        target != Leave::Dismiss
            && self
                .editor
                .as_ref()
                .is_some_and(|saved| *saved != data["d"])
    }
}

impl Settings {
    pub fn request_quit(&mut self, w: &mut Window, cx: &mut Cx) {
        self.leave(Leave::Quit, w, cx);
    }
    pub(super) fn guard(&mut self, target: Leave, w: &mut Window, cx: &mut Cx) -> bool {
        if self.drafts.pending.is_some() {
            return true;
        }
        if !self.drafts.dirty(&self.data, target) {
            return false;
        }
        if self.modal == Some(Modal::Sounds)
            || self.drafts.service.as_ref() == Some(&self.data["form"])
        {
            self.close_modal();
        }
        self.menu = None;
        self.confirm = None;
        self.toast = None;
        self.recording = false;
        self.drafts.pending = Some(target);
        self.drafts.focus = w.focused(cx);
        self.keys.resume.focus(w);
        cx.notify();
        true
    }

    pub(super) fn leave(&mut self, target: Leave, w: &mut Window, cx: &mut Cx) {
        if self.guard(target, w, cx) {
            return;
        }
        match target {
            Leave::Go(page) => self.navigate(page, w, cx),
            Leave::Dismiss => self.close_modal(),
            Leave::Close => w.remove_window(),
            Leave::Quit => {
                if let Err(e) = panel::ask(json!(["quit"])) {
                    self.note(e);
                }
            }
        }
    }

    pub(super) fn resume_edit(&mut self, w: &mut Window, cx: &mut Cx) {
        self.drafts.pending = None;
        if let Some(focus) = self.drafts.focus.take() {
            focus.focus(w);
        }
        cx.notify();
    }

    fn resolve_leave(&mut self, save: bool, w: &mut Window, cx: &mut Cx) -> Done {
        let Some(target) = self.drafts.pending.take() else {
            return Ok(());
        };
        self.drafts.focus = None;
        if let Some(Modal::Service(key, index)) = self.modal {
            if save {
                self.submit_service(key, index, w, cx)?;
            } else {
                self.close_modal();
            }
        } else if save {
            self.commit(w, cx)?;
        } else {
            self.drafts.editor = None;
        }
        // A nested service save may have changed the trigger's selected service.
        self.leave(target, w, cx);
        Ok(())
    }

    pub(super) fn leave_dialog(&self) -> Stateful<Div> {
        let u = &self.ui;
        let title = if self.drafts.service.is_some() {
            "保存服务设置的修改？"
        } else if !self.drafts.can_commit_editor() {
            "放弃新建触发器？"
        } else {
            "保存触发器的修改？"
        };
        u.layer().track_focus(&self.keys.draft).child(
            col()
                .bg(u.bg())
                .rounded_lg()
                .shadow_lg()
                .p_6()
                .gap_4()
                .w(px(420.))
                .child(section_title(title))
                .child(u.small("放弃后，本次未保存的修改将丢失。"))
                .child(
                    row()
                        .justify_between()
                        .child(
                            u.button("放弃修改", |s, w, cx| s.resolve_leave(false, w, cx))
                                .text_color(u.danger()),
                        )
                        .child(
                            row()
                                .child(
                                    u.button("继续编辑", |s, w, cx| {
                                        s.resume_edit(w, cx);
                                        Ok(())
                                    })
                                    .track_focus(&self.keys.resume),
                                )
                                .when(
                                    self.drafts.service.is_some()
                                        || self.drafts.can_commit_editor(),
                                    |r| {
                                        r.child(u.primary("保存", |s, w, cx| {
                                            s.resolve_leave(true, w, cx)
                                        }))
                                    },
                                ),
                        ),
                ),
        )
    }

    pub(super) fn invalid(
        &mut self,
        path: &str,
        msg: impl Into<String>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Done {
        if self.drafts.step.is_some() && path.starts_with("/d/") {
            self.show_step(Step::for_error(path), w);
        }
        let scroll = if self.modal.is_some() {
            &self.dialog_scroll
        } else {
            &self.scroll
        };
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let wizard_scroll =
            (self.drafts.step.is_some() && path.starts_with("/d/")).then(|| scroll.clone());
        let msg = msg.into();
        self.drafts.error = Some((path.into(), msg.clone(), anchor.clone()));
        if let Some(input) = self.inputs.get(path) {
            input.update(cx, |i, cx| i.focus(w, cx));
        }
        w.on_next_frame(move |w, cx| {
            anchor.scroll_to(w, cx);
            w.on_next_frame(move |w, _| {
                // Wizard errors sit below the input. Keep its label and focus ring in view.
                if let Some(scroll) = wizard_scroll {
                    let y = (scroll.offset().y + px(164.)).min(px(0.));
                    scroll.set_offset(point(px(0.), y));
                }
                w.refresh();
            });
            w.refresh();
        });
        Err(msg)
    }

    pub(super) fn error_at(&self, path: &str) -> Option<Stateful<Div>> {
        if let Some(msg) = self.drafts.inline.get(path)
            && !self
                .drafts
                .error
                .as_ref()
                .is_some_and(|(key, _, _)| key == path)
        {
            return Some(
                div()
                    .id(SharedString::from(format!("inline-{path}")))
                    .text_color(self.ui.danger())
                    .text_size(px(13.))
                    .child(msg.clone()),
            );
        }
        let (key, msg, anchor) = self.drafts.error.as_ref()?;
        (key == path).then(|| {
            div()
                .id("validation-error")
                .anchor_scroll(Some(anchor.clone()))
                .text_color(self.ui.danger())
                .text_size(px(13.))
                .child(msg.clone())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Drafts, Leave, Page, Step, json};
    #[test]
    fn creation_requires_the_effects_step_but_single_page_editing_does_not() {
        let mut drafts = Drafts::default();
        assert!(drafts.can_commit_editor());
        for step in [Step::Source, Step::Content, Step::Effects, Step::Content] {
            drafts.step = Some(step);
            assert_eq!(drafts.can_commit_editor(), step == Step::Effects);
        }
    }

    #[test]
    fn nested_drafts_guard_only_the_scope_being_left() {
        let mut data = json!({"d":{"name":"A"},"form":{"port":1883}});
        let drafts = Drafts {
            editor: Some(data["d"].clone()),
            service: Some(data["form"].clone()),
            ..Default::default()
        };
        assert!(!drafts.dirty(&data, Leave::Close));
        data["d"]["name"] = json!("B");
        assert!(!drafts.dirty(&data, Leave::Dismiss));
        for target in [Leave::Go(Page::List), Leave::Close, Leave::Quit] {
            assert!(drafts.dirty(&data, target));
        }
        data["form"]["port"] = json!(8883);
        assert!(drafts.dirty(&data, Leave::Dismiss));
        data["d"]["name"] = json!("A");
        assert!(drafts.dirty(&data, Leave::Close));
    }
}
