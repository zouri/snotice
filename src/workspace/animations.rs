use super::*;
use crate::hooks::ANIMATIONS;
use image::{Frame, RgbaImage};
use std::{
    ffi::{CString, c_char, c_void},
    sync::{Arc, Weak},
};

unsafe extern "C" {
    fn animation_screen_aspect(cursor: bool) -> f64;
    fn animation_frames(
        id: *const c_char,
        poster: bool,
        context: *mut c_void,
        receive: extern "C" fn(*mut c_void, *const u8, usize, usize) -> bool,
    ) -> f64;
}

pub(super) struct Preview {
    id: Arc<str>,
    poster: bool,
    clip: Option<Clip>,
    failed: bool,
}

struct Clip {
    frames: Arc<RenderImage>,
    aspect: f32,
    duration: f64,
    started: Instant,
}

struct Decoder {
    owner: Weak<str>,
    frames: Vec<Frame>,
}

extern "C" fn receive_frame(
    context: *mut c_void,
    pixels: *const u8,
    width: usize,
    height: usize,
) -> bool {
    // The Swift decoder calls synchronously with a tightly packed BGRA buffer.
    let decoder = unsafe { &mut *context.cast::<Decoder>() };
    if decoder.owner.strong_count() == 0 {
        return false;
    }
    let mut data = unsafe { std::slice::from_raw_parts(pixels, width * height * 4) }.to_vec();
    // GPUI's image shader expects straight alpha rather than Core Graphics' premultiplied colors.
    for pixel in data.as_chunks_mut::<4>().0 {
        let alpha = pixel[3] as u16;
        if (1..255).contains(&alpha) {
            for channel in &mut pixel[..3] {
                *channel = ((*channel as u16 * 255 / alpha).min(255)) as u8;
            }
        }
    }
    let Some(buffer) = RgbaImage::from_raw(width as u32, height as u32, data) else {
        return false;
    };
    decoder.frames.push(Frame::new(buffer));
    true
}

pub(super) fn poster(id: &str) -> Option<Arc<RenderImage>> {
    let owner: Arc<str> = id.into();
    load_clip(id, Arc::downgrade(&owner), true).map(|clip| clip.frames)
}

fn load_clip(id: &str, owner: Weak<str>, poster: bool) -> Option<Clip> {
    let id = CString::new(id).ok()?;
    let mut decoder = Decoder {
        owner,
        frames: Vec::new(),
    };
    let duration = unsafe {
        animation_frames(
            id.as_ptr(),
            poster,
            (&mut decoder as *mut Decoder).cast(),
            receive_frame,
        )
    };
    if duration <= 0.0 {
        return None;
    }
    let (width, height) = decoder.frames.first()?.buffer().dimensions();
    Some(Clip {
        frames: Arc::new(RenderImage::new(decoder.frames)),
        aspect: width as f32 / height as f32,
        duration,
        started: Instant::now(),
    })
}

#[derive(Clone, Copy)]
pub(super) struct PositionDrag {
    pointer: Point<Pixels>,
    initial: Point<f64>,
    travel: Size<Pixels>,
    snap: bool,
    guides: Point<Option<u8>>,
}

impl PositionDrag {
    fn axis(
        initial: f64,
        delta: Pixels,
        travel: Pixels,
        snap: bool,
        guide: &mut Option<u8>,
    ) -> f64 {
        if travel < px(1.) {
            *guide = None;
            return initial;
        }
        // Always use the original grab point so the pointer can escape a snap.
        let offset = (travel * (initial as f32 / 100.) + delta).clamp(px(0.), travel);
        let ratio = offset / travel;
        let nearest = (ratio * 2.).round() as u8 * 50;
        let distance = (offset - travel * (f32::from(nearest) / 100.)).abs();
        // Release a little farther out to avoid flickering. Keep room between
        // targets even when the video almost fills the available screen.
        let radius = px(6.).min(travel * 0.12);
        let threshold = if *guide == Some(nearest) {
            radius * 1.5
        } else {
            radius
        };
        *guide = (snap && distance <= threshold).then_some(nearest);
        guide
            .map(f64::from)
            .unwrap_or_else(|| f64::from((ratio * 100.).round()))
    }

    pub(super) fn position(&mut self, pos: Point<Pixels>) -> Point<f64> {
        let delta = pos - self.pointer;
        point(
            Self::axis(
                self.initial.x,
                delta.x,
                self.travel.width,
                self.snap,
                &mut self.guides.x,
            ),
            Self::axis(
                self.initial.y,
                delta.y,
                self.travel.height,
                self.snap,
                &mut self.guides.y,
            ),
        )
    }

    fn draw_guides(self, mut stage: Div, screen: Size<Pixels>) -> Div {
        let line = || div().absolute().bg(rgb(0x49e6bc));
        let thickness = px(2.);
        if let Some(x) = self.guides.x {
            let left = (screen.width - thickness) * (f32::from(x) / 100.);
            stage = stage.child(line().top_0().left(left).w(thickness).h_full());
        }
        if let Some(y) = self.guides.y {
            let top = (screen.height - thickness) * (f32::from(y) / 100.);
            stage = stage.child(line().left_0().top(top).h(thickness).w_full());
        }
        stage
    }
}

fn preview_size(screen: Size<Pixels>, aspect: f32, percent: f32) -> Size<Pixels> {
    let height = (screen.height * (percent / 100.)).min(screen.width / aspect);
    size((height * aspect).min(screen.width), height)
}

#[derive(Clone, Copy)]
pub(super) struct ResizeDrag {
    pointer: Point<Pixels>,
    initial: Point<f64>,
    screen: Size<Pixels>,
    aspect: f32,
    percent: f32,
    left: bool,
    top: bool,
}

impl ResizeDrag {
    pub(super) fn resize(self, pos: Point<Pixels>) -> (f64, Point<f64>) {
        let old = preview_size(self.screen, self.aspect, self.percent);
        let delta = pos - self.pointer;
        let dx = if self.left { -delta.x } else { delta.x };
        let dy = if self.top { -delta.y } else { delta.y };
        // Project the pointer onto the video's diagonal so either axis can resize it.
        let change = (dx * self.aspect + dy) / (1. + self.aspect * self.aspect);
        let limit = (self.screen.width / self.screen.height / self.aspect * 100.)
            .ceil()
            .clamp(10., 100.);
        // A wide clip may already fill the width below the slider's requested size.
        if self.percent >= limit && change > self.screen.height * -0.005 {
            return (self.percent.into(), self.initial);
        }
        let percent = ((old.height + change) / self.screen.height * 100.)
            .round()
            .clamp(10., limit);
        let new = preview_size(self.screen, self.aspect, percent);
        // The position percentages refer to remaining travel, not screen coordinates.
        let anchor =
            |initial: f64, screen: Pixels, before: Pixels, after: Pixels, leading: bool| {
                let travel = screen - after;
                if travel < px(1.) {
                    return initial;
                }
                let offset = (screen - before) * (initial as f32 / 100.);
                let origin = if leading {
                    offset + before - after
                } else {
                    offset
                };
                f64::from((origin / travel * 100.).round().clamp(0., 100.))
            };
        let position = point(
            anchor(
                self.initial.x,
                self.screen.width,
                old.width,
                new.width,
                self.left,
            ),
            anchor(
                self.initial.y,
                self.screen.height,
                old.height,
                new.height,
                self.top,
            ),
        );
        (f64::from(percent), position)
    }
}

fn resumed_start(started: Instant, paused: Instant, now: Instant) -> Instant {
    // A clip decoded while inactive should start at its first frame.
    now - paused.saturating_duration_since(started)
}

impl Settings {
    pub(super) fn resume_previews(&mut self) {
        let Some(paused) = self.paused_at.take() else {
            return;
        };
        let now = Instant::now();
        self.start = resumed_start(self.start, paused, now);
        if let Some(clip) = self
            .animation_preview
            .as_mut()
            .and_then(|p| p.clip.as_mut())
        {
            clip.started = resumed_start(clip.started, paused, now);
        }
    }

    pub(super) fn sync_animation_preview(&mut self, w: &mut Window, cx: &mut Cx) {
        let rule = &self.data["d"];
        let selected = (matches!(self.page, Page::Edit(_))
            && (self.drafts.step.is_none()
                || (self.drafts.step == Some(Step::Effects)
                    && self.expanded.contains("effect-settings")))
            && self.expanded.contains("fx5")
            && rule["cfg"]["animationPosition"] == "custom")
            .then(|| strv(&rule["cfg"]["animation"]));
        let poster = self.reduced_motion;
        if self.animation_preview.as_ref().map(|p| (&*p.id, p.poster))
            == selected.map(|id| (id, poster))
        {
            return;
        }
        if let Some(old) = self.animation_preview.take()
            && let Some(clip) = old.clip
        {
            let _ = w.drop_image(clip.frames);
        }
        let Some(selected) = selected else { return };
        let id: Arc<str> = selected.into();
        let token = Arc::downgrade(&id);
        self.animation_preview = Some(Preview {
            id,
            poster,
            clip: None,
            failed: false,
        });
        let read = cx.background_executor().spawn({
            let file = selected.to_owned();
            let owner = token.clone();
            async move { load_clip(&file, owner, poster) }
        });
        cx.spawn(async move |weak, cx| {
            let clip = read.await;
            let _ = weak.update(cx, |s, cx| {
                if let Some(preview) = &mut s.animation_preview
                    && token.ptr_eq(&Arc::downgrade(&preview.id))
                {
                    preview.failed = clip.is_none();
                    preview.clip = clip;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn position_preview(&self, snap: bool) -> Div {
        let cfg = &self.data["d"]["cfg"];
        let aspect = unsafe { animation_screen_aspect(self.cfg["display"] == "cursor") } as f32;
        let height = 224_f32.min(440. / aspect);
        let screen = size(px(height * aspect), px(height));
        let stage = div()
            .relative()
            .w(screen.width)
            .h(screen.height)
            .flex_shrink_0()
            .overflow_hidden()
            .bg(rgb(0x182332))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(relative(0.5))
                    .w(px(1.))
                    .h_full()
                    .bg(rgba(0xffffff22)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(relative(0.5))
                    .h(px(1.))
                    .w_full()
                    .bg(rgba(0xffffff22)),
            );
        let holder = row().justify_center();
        let Some(clip) = self
            .animation_preview
            .as_ref()
            .and_then(|p| p.clip.as_ref())
        else {
            let failed = self.animation_preview.as_ref().is_some_and(|p| p.failed);
            return holder.child(
                stage
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(white())
                    .child(if failed {
                        "无法预览此视频"
                    } else {
                        "正在加载…"
                    }),
            );
        };
        let percent = cfg["animationSize"].as_f64().unwrap_or(42.) as f32;
        let aspect = clip.aspect;
        let video = preview_size(screen, aspect, percent);
        let travel = size(screen.width - video.width, screen.height - video.height);
        let initial = point(
            cfg["animationX"].as_f64().unwrap_or(50.),
            cfg["animationY"].as_f64().unwrap_or(50.),
        );
        let opacity = cfg["animationOpacity"].as_f64().unwrap_or(100.) as f32 / 100.;
        let speed = cfg["animationSpeed"].as_f64().unwrap_or(100.) / 100.;
        let frames = clip.frames.clone();
        let duration = clip.duration;
        let elapsed = self
            .paused_at
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(clip.started);
        let moving = matches!(self.drag, Some(DragState::Animation(_)));
        let dragging = moving || matches!(self.drag, Some(DragState::Resize(_)));
        let weak = self.ui.view.clone();
        let origin = point(
            travel.width * (initial.x as f32 / 100.),
            travel.height * (initial.y as f32 / 100.),
        );
        let target = div()
            .absolute()
            .w(video.width)
            .h(video.height)
            .left(origin.x)
            .top(origin.y)
            .cursor(if moving {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .child(
                div().size_full().opacity(opacity).child(
                    canvas(
                        |_, _, _| {},
                        move |b, _, w, _| {
                            if !w.content_mask().bounds.intersects(&b) {
                                return;
                            }
                            let phase = (elapsed.as_secs_f64() * speed / duration).fract();
                            let index = (phase * frames.frame_count() as f64) as usize;
                            let _ =
                                w.paint_image(b, Corners::default(), frames.clone(), index, false);
                            if frames.frame_count() > 1 && w.is_window_active() {
                                w.request_animation_frame();
                            }
                        },
                    )
                    .size_full(),
                ),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(if dragging {
                        rgb(0x72cdff)
                    } else {
                        rgb(0x679cd0)
                    }),
            )
            .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                let _ = weak.update(cx, |s, cx| {
                    s.drag = Some(DragState::Animation(PositionDrag {
                        pointer: e.position,
                        initial,
                        travel,
                        snap,
                        guides: Default::default(),
                    }));
                    cx.notify();
                });
                cx.stop_propagation();
            });
        let mut stage = stage.child(target);
        if let Some(DragState::Animation(drag)) = self.drag {
            stage = drag.draw_guides(stage, screen);
        }
        for (left, top) in [(true, true), (false, true), (true, false), (false, false)] {
            let x = if left {
                origin.x
            } else {
                origin.x + video.width
            };
            let y = if top {
                origin.y
            } else {
                origin.y + video.height
            };
            let weak = self.ui.view.clone();
            let cursor = if left == top {
                CursorStyle::ResizeUpLeftDownRight
            } else {
                CursorStyle::ResizeUpRightDownLeft
            };
            // Keep each grip visible at the screen edge, with a larger invisible hit area.
            stage = stage.child(
                div()
                    .absolute()
                    .size(px(16.))
                    .left(x.clamp(px(4.), screen.width - px(4.)) - px(8.))
                    .top(y.clamp(px(4.), screen.height - px(4.)) - px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(cursor)
                    .child(
                        div()
                            .size(px(8.))
                            .rounded(px(2.))
                            .bg(white())
                            .border_1()
                            .border_color(rgb(0x327bcc)),
                    )
                    .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                        let _ = weak.update(cx, |s, cx| {
                            s.drag = Some(DragState::Resize(ResizeDrag {
                                pointer: e.position,
                                initial,
                                screen,
                                aspect,
                                percent,
                                left,
                                top,
                            }));
                            cx.notify();
                        });
                        cx.stop_propagation();
                    }),
            );
        }
        holder.child(stage)
    }

    pub(super) fn animation_controls(&self) -> Div {
        let u = &self.ui;
        let selected = strv(&self.data["d"]["cfg"]["animation"]);
        let mut choices = opts(&ANIMATIONS);
        let mut tiles = row().gap_2();
        for (id, title) in ANIMATIONS {
            let active = id == selected;
            let hover = u.hover();
            tiles = tiles.child(
                u.click(
                    col()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .rounded(px(7.))
                        .border_2()
                        .border_color(if active { u.accent() } else { u.line() })
                        .overflow_hidden()
                        .bg(if active { u.tint() } else { u.bg() })
                        .child(
                            row().w_full().justify_center().bg(rgb(0x111323)).child(
                                img(ImageSource::Resource(Resource::Embedded(id.into())))
                                    .w_full()
                                    .h(px(98.))
                                    .object_fit(ObjectFit::Contain),
                            ),
                        )
                        .child(div().py_1().child(title)),
                    move |s, _, _| {
                        s.data["d"]["cfg"]["animation"] = json!(id);
                        Ok(())
                    },
                )
                .when(!active, |tile| tile.hover(move |tile| tile.bg(hover))),
            );
        }
        for file in arr(&self.animations["custom"]).iter().map(strv) {
            let name = strv(&self.animations["names"][file]);
            choices.push((format!("custom:{file}"), format!("自定义 · {name}")));
        }
        if !choices.iter().any(|(id, _)| id == selected) {
            choices.push((selected.to_owned(), format!("{selected}（文件缺失）")));
        }
        col().gap_3().child(tiles).child(
            row()
                .child(
                    u.select(selected, choices, |s, id, _, _| {
                        s.data["d"]["cfg"]["animation"] = json!(id);
                        Ok(())
                    })
                    .flex_1()
                    .min_w_0(),
                )
                .child(
                    u.button("导入透明视频…", |s, _, cx| {
                        let rx = sounds::pick(MediaTab::Animations, None);
                        // A background import may finish after switching to another draft.
                        let draft = s.inputs["/d/name"].entity_id();
                        cx.spawn(async move |weak, cx| {
                            let Ok((success, file)) = rx.recv().await else {
                                return;
                            };
                            let _ = weak.update(cx, |s, cx| {
                                if s.inputs
                                    .get("/d/name")
                                    .is_none_or(|i| i.entity_id() != draft)
                                {
                                    return;
                                }
                                if success {
                                    match media(json!(["animation-files"])) {
                                        Ok(files) => {
                                            s.animations = files;
                                            s.data["d"]["cfg"]["animation"] =
                                                json!(format!("custom:{file}"));
                                            s.note("已导入并选中动画特效");
                                        }
                                        Err(e) => s.note(e),
                                    }
                                } else {
                                    s.note(file);
                                }
                                cx.notify()
                            });
                        })
                        .detach();
                        Ok(())
                    })
                    .bg(u.bg()),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn preview_clock_excludes_inactive_time() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let paused = start + Duration::from_millis(350);
        let now = paused + Duration::from_secs(30);
        assert_eq!(
            now - super::resumed_start(start, paused, now),
            Duration::from_millis(350)
        );
        assert_eq!(
            super::resumed_start(paused + Duration::from_secs(2), paused, now),
            now
        );
    }

    use super::{PositionDrag, ResizeDrag, preview_size};
    use gpui::{point, px, size};

    fn resize_drag(left: bool, top: bool) -> ResizeDrag {
        ResizeDrag {
            pointer: point(px(92.), px(54.)),
            initial: point(50., 50.),
            screen: size(px(400.), px(200.)),
            aspect: 2.,
            percent: 40.,
            left,
            top,
        }
    }

    #[test]
    fn all_corners_scale_about_the_opposite_corner() {
        for (left, dx, x) in [(true, -40., 40.), (false, 40., 60.)] {
            for (top, dy, y) in [(true, -20., 40.), (false, 20., 60.)] {
                let drag = resize_drag(left, top);
                assert_eq!(drag.resize(drag.pointer), (40., drag.initial));
                let pos = drag.pointer + point(px(dx), px(dy));
                assert_eq!(drag.resize(pos), (50., point(x, y)));
                let pos = drag.pointer - point(px(dx), px(dy));
                assert_eq!(drag.resize(pos).0, 30.);
            }
        }
    }

    #[test]
    fn resize_keeps_video_inside_screen_and_respects_slider_limits() {
        let drag = resize_drag(false, false);
        assert_eq!(drag.resize(point(px(-500.), px(-500.))).0, 10.);
        assert_eq!(drag.resize(point(px(900.), px(900.))).0, 100.);
        assert_eq!(
            drag.resize(drag.pointer + point(px(160.), px(80.))),
            (80., point(100., 100.))
        );

        let wide = ResizeDrag {
            aspect: 4.,
            percent: 80.,
            ..drag
        };
        assert_eq!(wide.resize(wide.pointer), (80., wide.initial));
        assert_eq!(wide.resize(wide.pointer - point(px(80.), px(20.))).0, 40.);
    }

    #[test]
    fn drag_preserves_grab_offset_and_clamps_to_screen() {
        let mut drag = PositionDrag {
            pointer: point(px(103.), px(84.)),
            initial: point(35., 60.),
            travel: size(px(200.), px(120.)),
            snap: true,
            guides: Default::default(),
        };
        assert_eq!(drag.position(drag.pointer), drag.initial);
        assert_eq!(drag.position(point(px(143.), px(54.))), point(55., 35.));
        assert_eq!(drag.position(point(px(-200.), px(321.))), point(0., 100.));
        assert_eq!(drag.position(point(px(400.), px(-2.))), point(100., 0.));
    }

    #[test]
    fn dragging_snaps_independently_to_center_and_all_four_edges() {
        let mut drag = PositionDrag {
            pointer: point(px(30.), px(80.)),
            initial: point(10., 35.),
            travel: size(px(200.), px(100.)),
            snap: true,
            guides: Default::default(),
        };
        let start = drag.pointer;
        for (dx, dy, x, y) in [
            (75., 19., 50, 50),
            (-15., 61., 0, 100),
            (176., -30., 100, 0),
        ] {
            assert_eq!(
                drag.position(start + point(px(dx), px(dy))),
                point(f64::from(x), f64::from(y))
            );
            assert_eq!(drag.guides, point(Some(x), Some(y)));
        }
        assert_eq!(
            drag.position(start + point(px(80.), px(32.))),
            point(50., 67.)
        );
        assert_eq!(drag.guides, point(Some(50), None));
    }

    #[test]
    fn snap_uses_preview_pixels_and_releases_without_jitter() {
        let mut guide = None;
        for (dx, expected, active) in [
            (7., 57., None),
            (6., 50., Some(50)),
            (8., 50., Some(50)),
            (10., 60., None),
            (8., 58., None),
        ] {
            assert_eq!(
                PositionDrag::axis(50., px(dx), px(100.), true, &mut guide),
                expected
            );
            assert_eq!(guide, active);
        }
        assert_eq!(
            PositionDrag::axis(50., px(7.), px(350.), true, &mut guide),
            52.
        );
        assert_eq!(
            PositionDrag::axis(50., px(1.), px(10.), true, &mut guide),
            50.
        );
        assert_eq!(
            PositionDrag::axis(50., px(2.), px(10.), true, &mut guide),
            70.
        );
        assert_eq!(guide, None);
        assert_eq!(
            PositionDrag::axis(50., px(4.), px(0.), true, &mut guide),
            50.
        );
        assert_eq!(guide, None);
    }

    #[test]
    fn disabled_snap_allows_free_drag_near_targets_without_guides() {
        let mut drag = PositionDrag {
            pointer: point(px(50.), px(50.)),
            initial: point(50., 50.),
            travel: size(px(100.), px(100.)),
            snap: false,
            guides: Default::default(),
        };
        assert_eq!(drag.position(point(px(47.), px(98.))), point(47., 98.));
        assert_eq!(drag.guides, point(None, None));
        assert_eq!(drag.position(point(px(-5.), px(120.))), point(0., 100.));
        assert_eq!(drag.guides, point(None, None));
    }

    #[test]
    fn preview_fits_and_preserves_positions_on_locked_axes() {
        let screen = size(px(400.), px(200.));
        assert_eq!(preview_size(screen, 1.25, 50.), size(px(125.), px(100.)));
        assert_eq!(preview_size(screen, 4., 80.), size(px(400.), px(100.)));
        assert_eq!(preview_size(screen, 0.5, 100.), size(px(100.), px(200.)));
        let mut drag = PositionDrag {
            pointer: point(px(0.), px(0.)),
            initial: point(73., 32.),
            travel: size(px(0.), px(100.)),
            snap: true,
            guides: Default::default(),
        };
        assert_eq!(drag.position(point(px(20.), px(10.))), point(73., 42.));
    }
}
