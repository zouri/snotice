use super::*;

gpui::actions!(snotice, [RevealFocus, BeforeResize]);

pub(super) struct Keyboard {
    pub dialog: FocusHandle,
    pub confirmation: FocusHandle,
    pub draft: FocusHandle,
    pub cancel: FocusHandle,
    pub resume: FocusHandle,
    pub menu_origin: Option<FocusHandle>,
    pub click_at: Point<Pixels>,
    pub suppress_enter: bool,
    dialog_origin: Option<FocusHandle>,
    confirm_origin: Option<FocusHandle>,
}

impl Keyboard {
    pub fn new(cx: &mut Cx) -> Self {
        Self {
            dialog: cx.focus_handle(),
            confirmation: cx.focus_handle(),
            draft: cx.focus_handle(),
            cancel: cx.focus_handle().tab_stop(true),
            resume: cx.focus_handle().tab_stop(true),
            menu_origin: None,
            click_at: Point::default(),
            suppress_enter: false,
            dialog_origin: None,
            confirm_origin: None,
        }
    }
    pub fn reset(&mut self) {
        self.dialog_origin = None;
        self.confirm_origin = None;
        self.menu_origin = None;
    }
}

impl Settings {
    pub(super) fn follow_resize(&mut self, w: &mut Window, cx: &mut Cx) {
        let size = w.viewport_size();
        if size != self.viewport {
            self.viewport = size;
            // Read the previous frame first: resizing must not pull a manually
            // scrolled page back to a control the user has already left behind.
            if let Some(focus) = w.focused(cx) {
                focus.dispatch_action(&BeforeResize, w, cx);
            }
        }
    }
    pub(super) fn sync_focus(&mut self, w: &mut Window, cx: &mut Cx) {
        let keys = &mut self.keys;
        if self.confirm.is_none()
            && let Some(origin) = keys.confirm_origin.take()
            && self.drafts.pending.is_none()
        {
            origin.focus(w);
        }
        if self.modal.is_none()
            && let Some(origin) = keys.dialog_origin.take()
            && self.drafts.pending.is_none()
        {
            origin.focus(w);
        }
        if self.modal.is_some() && keys.dialog_origin.is_none() {
            keys.dialog_origin = Some(w.focused(cx).unwrap_or_else(|| self.focus.clone()));
            keys.dialog.focus(w);
            let dialog = keys.dialog.clone();
            w.on_next_frame(move |w, _| {
                if dialog.is_focused(w) {
                    w.focus_next();
                }
            });
        }
        if self.confirm.is_some() && keys.confirm_origin.is_none() {
            keys.confirm_origin = Some(w.focused(cx).unwrap_or_else(|| self.focus.clone()));
            keys.cancel.focus(w);
        }
        self.ui.focused_input = self
            .inputs
            .iter()
            .find_map(|(key, input)| input.focus_handle(cx).is_focused(w).then(|| key.clone()));
    }

    pub(super) fn restore_menu(&mut self, w: &mut Window) {
        self.menu = None;
        self.keys
            .menu_origin
            .take()
            .unwrap_or_else(|| self.focus.clone())
            .focus(w);
    }

    pub(super) fn advance(&mut self, backwards: bool, w: &mut Window, cx: &mut Cx) {
        if self.menu.is_some() {
            self.restore_menu(w);
            return;
        }
        let scope = if self.drafts.pending.is_some() {
            Some(&self.keys.draft)
        } else if self.confirm.is_some() {
            Some(&self.keys.confirmation)
        } else if self.modal.is_some() {
            Some(&self.keys.dialog)
        } else {
            None
        };

        if backwards {
            w.focus_prev()
        } else {
            w.focus_next()
        }
        // Only the top layer owns Tab. Its controls are last in paint order.
        if let Some(scope) = scope
            && !scope.contains_focused(w, cx)
        {
            if backwards {
                self.focus.focus(w);
                w.focus_prev();
            } else {
                scope.focus(w);
                w.focus_next();
            }
        }
        w.dispatch_action(Box::new(RevealFocus), cx);
    }
}

fn delta(top: Pixels, bottom: Pixels, viewport: Bounds<Pixels>) -> Pixels {
    let margin = px(12.);
    if top < viewport.top() + margin {
        viewport.top() + margin - top
    } else if bottom > viewport.bottom() - margin {
        viewport.bottom() - margin - bottom
    } else {
        px(0.)
    }
}

impl Ui {
    // The scroll view has one nested child, so a tab stop isn't a scroll_to_item index.
    pub(super) fn reveal(&self, node: Div) -> Div {
        let Some(scroll) = self.scroll.as_ref().cloned() else {
            return node;
        };
        let cell = Rc::new(Cell::new(None));
        let measured = cell.clone();
        let measuring = scroll.clone();
        let viewport = scroll.clone();
        let reveal = move |b: Bounds<Pixels>, offset: Point<Pixels>, w: &mut Window| {
            let change = delta(b.top(), b.bottom(), scroll.bounds());
            if change != px(0.) {
                // Do not apply the row anchor's resize adjustment a second time.
                scroll.set_offset(offset + point(px(0.), change));
                w.refresh();
            }
        };
        let previous = cell.clone();
        node.on_children_prepainted(move |bounds, _, _| {
            measured.set(bounds.first().map(|b| (*b, measuring.offset())));
        })
        .on_action(move |_: &BeforeResize, w, cx| {
            cx.stop_propagation();
            if previous
                .get()
                .is_some_and(|(b, _)| b.intersects(&viewport.bounds()))
            {
                // Dispatch after the resized frame has measured the new control.
                w.dispatch_action(Box::new(RevealFocus), cx);
            }
        })
        .on_action(move |_: &RevealFocus, w, cx| {
            cx.stop_propagation();
            if let Some((b, offset)) = cell.get() {
                reveal(b, offset, w);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, delta, point, px, size};
    #[test]
    fn tab_reveals_only_clipped_controls() {
        let area = Bounds::new(point(px(0.), px(50.)), size(px(400.), px(300.)));
        assert_eq!(delta(px(70.), px(106.), area), px(0.));
        assert_eq!(delta(px(30.), px(66.), area), px(32.));
        assert_eq!(delta(px(330.), px(366.), area), px(-28.));
    }
}
