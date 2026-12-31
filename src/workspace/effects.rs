use super::*;
use gpui_component::Colorize;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub(super) struct RangeSpec(&'static str, &'static str, f64, f64, f64, &'static str);
const RANGES: &[RangeSpec] = &[
    RangeSpec("seconds", "停留时间", 1., 10., 1., "秒"),
    RangeSpec("edgeOpacity", "不透明度", 10., 100., 1., "%"),
    RangeSpec("width", "线条宽度", 2., 28., 1., "px"),
    RangeSpec("edgeTrail", "拖尾长度", 5., 50., 1., "%"),
    RangeSpec("edgeSpeed", "动画速度", 25., 400., 1., "%"),
    RangeSpec("edgeTime", "持续时间", 1., 8., 1., "秒"),
    RangeSpec("opacity", "不透明度", 5., 35., 1., "%"),
    RangeSpec("fillFrequency", "闪烁频率", 0.5, 2.5, 0.1, "Hz"),
    RangeSpec("fillTime", "持续时间", 1., 6., 1., "秒"),
    RangeSpec("size", "字号", 16., 60., 1., "px"),
    RangeSpec("inkOpacity", "文字不透明度", 10., 100., 1., "%"),
    RangeSpec("strokeWidth", "描边粗细", 0., 4., 0.5, "px"),
    RangeSpec("backgroundOpacity", "背景不透明度", 0., 100., 1., "%"),
    RangeSpec("scrollSpeed", "滚动速度", 25., 300., 1., "%"),
    RangeSpec("barrageTime", "持续时间", 1., 30., 1., "秒"),
    RangeSpec("lane", "距顶部", 10., 85., 1., "%"),
    RangeSpec("volume", "音量", 0., 100., 1., "%"),
    RangeSpec("animationX", "水平位置", 0., 100., 1., "%"),
    RangeSpec("animationY", "垂直位置", 0., 100., 1., "%"),
    RangeSpec("animationSize", "动画大小", 10., 100., 1., "%"),
    RangeSpec("animationOpacity", "不透明度", 0., 100., 1., "%"),
    RangeSpec("animationRepeat", "播放次数", 1., 10., 1., "次"),
    RangeSpec("animationInterval", "播放间隔", 0., 10., 0.1, "秒"),
    RangeSpec("animationSpeed", "播放速度", 50., 200., 1., "%"),
];
pub(super) fn range_for(path: &str) -> Option<RangeSpec> {
    let key = path.strip_prefix("/d/cfg/")?;
    RANGES.iter().find(|r| r.0 == key).copied()
}
fn color(v: &Value) -> Hsla {
    rgb(u32::from_str_radix(strv(v).trim_start_matches('#'), 16).unwrap_or(0)).into()
}

#[derive(Clone, Copy)]
pub(super) enum Track {
    Setting(RangeSpec),
    Trim(&'static str),
    Seek,
    Wave,
}
#[derive(Clone, Copy)]
pub(super) enum DragState {
    Horizontal {
        track: Track,
        bounds: Bounds<Pixels>,
        anchor: f64,
        offset: f64,
        edge: i8,
    },
    Animation(animations::PositionDrag),
    Resize(animations::ResizeDrag),
}

impl Settings {
    pub(super) fn init_effects(&mut self, w: &mut Window, cx: &mut Cx) -> Done {
        for &RangeSpec(k, ..) in RANGES {
            let path = format!("/d/cfg/{k}");
            if !self.inputs.contains_key(&path) {
                self.bind(&path, "", w, cx)
            }
        }
        for k in ["edge", "fill", "ink", "strokeColor", "barrageBackground"] {
            if self.colors.contains_key(k) {
                continue;
            }
            let selected = color(&self.data["d"]["cfg"][k]);
            let picker = cx.new(|cx| ColorPickerState::new(w, cx).default_value(selected));
            cx.subscribe(&picker, move |s, _, event, cx| {
                if let ColorPickerEvent::Change(Some(v)) = event {
                    s.data["d"]["cfg"][k] = json!(v.to_hex());
                    cx.notify()
                }
            })
            .detach();
            self.colors.insert(k, picker);
        }
        let fx = arr(&self.data["d"]["fx"]);
        if fx.contains(&json!(3)) && self.fonts.is_null() {
            self.fonts = media(json!(["fonts"])).unwrap_or_else(|_| {
                Value::Array(
                    cx.text_system()
                        .all_font_names()
                        .iter()
                        .map(|f| json!([f, f]))
                        .collect(),
                )
            })
        }
        if fx.contains(&json!(4)) {
            self.audio.loading = None;
            self.audio.library = media(json!(["list", false]))?
        }
        if fx.contains(&json!(5)) {
            self.animations = media(json!(["animation-files"]))?
        }
        Ok(())
    }
    pub(super) fn set_range(&mut self, spec: RangeSpec, n: f64) {
        let RangeSpec(key, _, min, max, step, _) = spec;
        let v = ((n.clamp(min, max) / step).round() * step * 10.).round() / 10.;
        let next = if step == 1. {
            json!(v as u64)
        } else {
            json!(v)
        };
        if self.data["d"]["cfg"][key] == next {
            return;
        }
        self.data["d"]["cfg"][key] = next;
        if key == "volume" {
            self.audio.pending = Some(Instant::now())
        }
    }
    pub(super) fn draggable(&self, node: Div, track: Track) -> Div {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let capture = bounds.clone();
        let weak = self.ui.view.clone();
        node.relative()
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| capture.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                let b: Bounds<Pixels> = bounds.get();
                if b.size.width <= px(0.) {
                    return;
                }
                let anchor = ((e.position.x - b.origin.x) / b.size.width) as f64;
                let _ = weak.update(cx, |s, cx| {
                    let (offset, edge) = s.wave_anchor(anchor, f32::from(b.size.width) as f64);
                    s.drag = Some(DragState::Horizontal {
                        track,
                        bounds: b,
                        anchor,
                        offset,
                        edge,
                    });
                    s.drag_to(e.position, w, cx)
                });
                cx.stop_propagation()
            })
    }
    pub(super) fn slider(&self, track: Track, value: f64) -> Stateful<Div> {
        let u = &self.ui;
        let ratio = relative(value.clamp(0., 1.) as f32);
        let weak = u.view.clone();
        u.tab_control(
            self.draggable(
                grow().h(px(26.)).flex().items_center().mx(px(10.)).child(
                    div()
                        .relative()
                        .h(px(8.))
                        .w_full()
                        .rounded_full()
                        .bg(u.line())
                        .child(div().h_full().w(ratio).rounded_full().bg(u.accent()))
                        .child(
                            div()
                                .absolute()
                                .top(-px(4.))
                                .left(ratio)
                                .ml(-px(12.))
                                .h(px(16.))
                                .w(px(24.))
                                .bg(white())
                                .rounded_full()
                                .shadow_sm()
                                .border_1()
                                .border_color(rgba(0x00000018)),
                        ),
                ),
                track,
            )
            .rounded_md(),
        )
        .on_key_down(move |e, w, cx| {
            if e.keystroke.modifiers.modified() {
                return;
            }
            let direction = match e.keystroke.key.as_str() {
                "left" | "down" => -1.,
                "right" | "up" => 1.,
                _ => return,
            };
            let _ = weak.update(cx, |s, cx| {
                match track {
                    Track::Setting(spec) => {
                        let current = s.data["d"]["cfg"][spec.0].as_f64().unwrap_or(spec.2);
                        s.update_range(spec, current + direction * spec.4, w, cx);
                    }
                    Track::Trim(key) => s.set_time(
                        key,
                        (value * s.audio.duration + direction * 0.1).clamp(0., s.audio.duration),
                        w,
                        cx,
                    ),
                    Track::Seek => s.seek((value + direction * 0.01).clamp(0., 1.)),
                    Track::Wave => return,
                }
                cx.notify();
            });
            w.prevent_default();
            cx.stop_propagation();
        })
    }
    fn update_range(&mut self, spec: RangeSpec, value: f64, w: &mut Window, cx: &mut Cx) {
        self.set_range(spec, value);
        let key = spec.0;
        let text = self.data["d"]["cfg"][key].to_string();
        self.inputs[&format!("/d/cfg/{key}")].update(cx, |i, cx| i.set_value(text, w, cx));
    }
    fn update_animation_position(&mut self, p: Point<f64>, w: &mut Window, cx: &mut Cx) {
        self.update_range(range_for("/d/cfg/animationX").unwrap(), p.x, w, cx);
        self.update_range(range_for("/d/cfg/animationY").unwrap(), p.y, w, cx);
    }
    pub(super) fn drag_to(&mut self, pos: Point<Pixels>, w: &mut Window, cx: &mut Cx) {
        match self.drag {
            None => return,
            Some(DragState::Animation(ref mut drag)) => {
                let position = drag.position(pos);
                self.update_animation_position(position, w, cx);
            }
            Some(DragState::Resize(drag)) => {
                let (percent, position) = drag.resize(pos);
                self.update_range(range_for("/d/cfg/animationSize").unwrap(), percent, w, cx);
                self.update_animation_position(position, w, cx);
            }
            Some(DragState::Horizontal {
                track,
                bounds,
                anchor,
                offset,
                edge,
            }) => {
                let ratio = (((pos.x - bounds.origin.x) / bounds.size.width) as f64).clamp(0., 1.);
                match track {
                    Track::Setting(spec) => {
                        self.update_range(spec, spec.2 + ratio * (spec.3 - spec.2), w, cx)
                    }
                    Track::Trim(key) => self.set_time(key, ratio * self.audio.duration, w, cx),
                    Track::Seek => self.seek(ratio),
                    Track::Wave => self.wave_drag(ratio, anchor, offset, edge, w, cx),
                }
            }
        }
        cx.notify()
    }
    pub(super) fn effect_label(&self, title: &'static str, width: f32) -> Div {
        if self.drafts.step.is_some() {
            self.field_label(title, false).w(px(134.))
        } else {
            div().w(px(width)).child(title)
        }
    }
    fn range(&self, k: &str) -> Div {
        let path = format!("/d/cfg/{k}");
        let spec = range_for(&path).unwrap();
        let value = self.data["d"]["cfg"][k].as_f64().unwrap_or_default();
        row()
            .gap_2()
            .child(self.effect_label(spec.1, 94.))
            .child(self.slider(Track::Setting(spec), (value - spec.2) / (spec.3 - spec.2)))
            .child(self.input(&path).flex_none().w(px(65.)))
            .child(self.ui.small(spec.5).w(px(20.)))
    }
    fn color_row(&self, k: &str, label: &'static str) -> Div {
        row()
            .child(self.effect_label(label, 90.))
            .child(ColorPicker::new(&self.colors[k]))
            .child(
                self.ui
                    .small(strv(&self.data["d"]["cfg"][k]).to_owned())
                    .font_family(crate::platform::MONOSPACE),
            )
    }
    fn select_cfg(
        &self,
        k: &'static str,
        label: &'static str,
        options: Vec<(String, String)>,
    ) -> Div {
        row().child(self.effect_label(label, 90.)).child(
            self.ui
                .select(
                    strv(&self.data["d"]["cfg"][k]),
                    options,
                    move |s, v, _, _| {
                        s.data["d"]["cfg"][k] = json!(v);
                        Ok(())
                    },
                )
                .flex_1()
                .min_w_0(),
        )
    }
    pub(super) fn effect(&self, n: usize, msg: &[String; 3]) -> Div {
        let u = &self.ui;
        let c = &self.data["d"]["cfg"];
        let mut box_ = col().mt_3().gap_4();
        if (1..=3).contains(&n) {
            let cfg = c.clone();
            let line = msg[2].clone();
            let reduced = self.reduced_motion;
            let time = if reduced {
                0.
            } else {
                self.paused_at
                    .unwrap_or_else(Instant::now)
                    .saturating_duration_since(self.start)
                    .as_secs_f32()
            };
            let colors = [u.bg(), u.hover()];
            box_ = box_.child(
                div()
                    .h(px(116.))
                    .rounded(px(7.))
                    .overflow_hidden()
                    .bg(if n == 1 { rgb(0x202328) } else { u.bg() })
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |b, _, w, cx| {
                                let mask = w.content_mask().bounds;
                                if !mask.intersects(&b) {
                                    return;
                                }
                                if !reduced && w.is_window_active() {
                                    w.request_animation_frame();
                                }
                                if n != 1 {
                                    checker(b, colors, w)
                                }
                                if n == 3 {
                                    barrage(b, &cfg, line, time, w, cx)
                                } else if reduced {
                                    let ink = color(&cfg[if n == 1 { "edge" } else { "fill" }]);
                                    w.paint_quad(
                                        outline(b, ink, BorderStyle::Solid)
                                            .border_widths(px(4.))
                                            .corner_radii(px(7.)),
                                    );
                                } else {
                                    flash(b, &cfg, n, time, w)
                                }
                            },
                        )
                        .size_full(),
                    ),
            );
        }
        match n {
            0 => box_
                .child(
                    row()
                        .justify_center()
                        .h(px(116.))
                        .rounded(px(7.))
                        .bg(linear_gradient(
                            125.,
                            linear_color_stop(u.color(0x98c8d8, 0x254c58), 0.),
                            linear_color_stop(u.color(0xe8c2cd, 0x754d62), 1.),
                        ))
                        .child(
                            row()
                                .w(px(360.))
                                .min_h(px(66.))
                                .px_3()
                                .py_2()
                                .rounded(px(18.))
                                .shadow_md()
                                .bg(if u.dark {
                                    rgba(0x242429e8)
                                } else {
                                    rgba(0xffffffe0)
                                })
                                .child(logo())
                                .child(
                                    col()
                                        .flex_1()
                                        .child(
                                            row()
                                                .child(bold(msg[0].clone()).truncate().flex_1())
                                                .child(u.small("现在")),
                                        )
                                        .child(div().truncate().child(msg[1].clone())),
                                ),
                        ),
                )
                .child(self.labeled("通知标题", "/d/cfg/title"))
                .when(crate::platform::desktop().notification_duration(), |r| {
                    r.child(self.range("seconds"))
                }),
            1 => box_
                .child(self.select_cfg(
                    "edgeStyle",
                    "边缘样式",
                    opts(&[
                        ("sweep", "流光"),
                        ("pulse", "呼吸"),
                        ("dual", "双流光"),
                        ("dash", "虚线"),
                        ("corner", "四角"),
                        ("rainbow", "彩虹"),
                    ]),
                ))
                .child(self.color_row("edge", "边缘颜色"))
                .child(self.range("edgeOpacity"))
                .child(self.range("width"))
                .when(matches!(strv(&c["edgeStyle"]), "sweep" | "dual"), |r| {
                    r.child(self.range("edgeTrail"))
                })
                .child(self.range("edgeSpeed"))
                .child(self.range("edgeTime")),
            2 => box_
                .child(self.color_row("fill", "闪光颜色"))
                .child(self.range("opacity"))
                .child(self.range("fillFrequency"))
                .child(self.range("fillTime")),
            3 => {
                let mut fonts = opts(&[("", "系统字体")]);
                fonts.extend(
                    arr(&self.fonts)
                        .iter()
                        .map(|v| (strv(&v[0]).into(), strv(&v[1]).into())),
                );
                box_.child(self.labeled("弹幕内容", "/d/cfg/line"))
                    .child(self.select_cfg("fontFamily", "字体", fonts))
                    .child(self.select_cfg(
                        "fontWeight",
                        "字重",
                        opts(&[
                            ("ultraLight", "极细"),
                            ("light", "细体"),
                            ("regular", "常规"),
                            ("medium", "中等"),
                            ("semibold", "半粗"),
                            ("bold", "粗体"),
                            ("black", "特粗"),
                        ]),
                    ))
                    .child(self.range("size"))
                    .child(self.color_row("ink", "文字颜色"))
                    .child(self.range("inkOpacity"))
                    .child(self.color_row("strokeColor", "描边颜色"))
                    .child(self.range("strokeWidth"))
                    .child(self.color_row("barrageBackground", "背景颜色"))
                    .child(self.range("backgroundOpacity"))
                    .child(self.range("scrollSpeed"))
                    .child(self.range("barrageTime"))
                    .child(self.range("lane"))
            }
            5 => {
                let custom = c["animationPosition"] == "custom";
                let snap = c["animationSnap"].as_bool().unwrap_or(true);
                let position = self
                    .select_cfg(
                        "animationPosition",
                        "播放位置",
                        opts(&crate::hooks::ANIMATION_POSITIONS),
                    )
                    .when(custom, |r| {
                        r.child(if self.drafts.step.is_some() {
                            self.field_label("自动吸附", false)
                        } else {
                            div().ml_4().child("自动吸附")
                        })
                        .child(u.switch(snap, move |s, _, _| {
                            s.data["d"]["cfg"]["animationSnap"] = json!(!snap);
                            Ok(())
                        }))
                    });
                box_.when(self.drafts.step.is_some(), |r| {
                    r.child(self.field_label("动画素材", false))
                })
                .child(self.animation_controls())
                .child(position)
                .when(custom, |r| {
                    r.child(self.position_preview(snap))
                        .child(self.range("animationX"))
                        .child(self.range("animationY"))
                })
                .child(self.range("animationSize"))
                .child(self.range("animationOpacity"))
                .child(self.range("animationRepeat"))
                .when(c["animationRepeat"].as_u64().unwrap_or(1) > 1, |r| {
                    r.child(self.range("animationInterval"))
                })
                .child(self.range("animationSpeed"))
            }
            _ => box_
                .child(self.sound_controls())
                .child(self.range("volume")),
        }
    }
}

fn checker(b: Bounds<Pixels>, colors: [Rgba; 2], w: &mut Window) {
    let step = px(12.);
    for y in 0..10 {
        for x in 0..(b.size.width / step).ceil() as usize {
            if (x + y) % 2 == 0 {
                w.paint_quad(fill(
                    Bounds::new(
                        b.origin + point(step * x as f32, step * y as f32),
                        size(step, step),
                    ),
                    colors[1],
                ))
            }
        }
    }
}
fn number(c: &Value, k: &str) -> f32 {
    c[k].as_f64().unwrap_or_default() as f32
}
fn barrage(b: Bounds<Pixels>, c: &Value, text: String, time: f32, w: &mut Window, cx: &mut App) {
    let family = strv(&c["fontFamily"]);
    let mut face = font(if family.is_empty() {
        ".SystemUIFont".to_string()
    } else {
        family.to_owned()
    });
    face.weight = FontWeight(match strv(&c["fontWeight"]) {
        "ultraLight" => 100.,
        "light" => 300.,
        "regular" => 400.,
        "medium" => 500.,
        "semibold" => 600.,
        "black" => 900.,
        _ => 700.,
    });
    let text = SharedString::from(text.replace(['\n', '\r'], " "));
    let size_px = px(number(c, "size"));
    let shape = |ink| {
        w.text_system().shape_line(
            text.clone(),
            size_px,
            &[TextRun {
                len: text.len(),
                font: face.clone(),
                color: ink,
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        )
    };
    let opacity = number(c, "inkOpacity") / 100.;
    let line = shape(color(&c["ink"]).opacity(opacity));
    let outline = shape(color(&c["strokeColor"]).opacity(opacity));
    let width = line.width + px(40.);
    let height = size_px * 1.2 + px(16.);
    let phase = (0.5 + time * number(c, "scrollSpeed") / 600.).fract();
    let origin = point(
        b.right() - (b.size.width + width) * phase,
        b.center().y - height * 0.5,
    );
    w.paint_quad(
        fill(
            Bounds::new(origin, size(width, height)),
            color(&c["barrageBackground"]).opacity(number(c, "backgroundOpacity") / 100.),
        )
        .corner_radii(px(12.)),
    );
    let at = origin + point(px(20.), px(8.));
    let stroke = px(number(c, "strokeWidth"));
    if stroke > px(0.) {
        for i in 0..8 {
            let a = i as f32 * PI / 4.;
            let _ = outline.paint(
                at + point(stroke * a.cos(), stroke * a.sin()),
                size_px * 1.2,
                w,
                cx,
            );
        }
    }
    let _ = line.paint(at, size_px * 1.2, w, cx);
}
fn flash(b: Bounds<Pixels>, c: &Value, n: usize, time: f32, w: &mut Window) {
    let duration = number(c, if n == 1 { "edgeTime" } else { "fillTime" });
    let elapsed = time % (duration + 0.45);
    if elapsed >= duration {
        return;
    }
    if n == 2 {
        let phase = (elapsed * number(c, "fillFrequency")).fract();
        let amp = if phase < 0.3 {
            phase / 0.3
        } else {
            ((0.85 - phase) / 0.55).max(0.)
        };
        w.paint_quad(fill(
            b,
            color(&c["fill"]).opacity(number(c, "opacity") / 200. * (1. - (PI * amp).cos())),
        ));
        return;
    }
    let phase = (elapsed * number(c, "edgeSpeed") / 200.).fract();
    let pulse = (1. - (phase * TAU).cos()) * 0.5;
    let style = strv(&c["edgeStyle"]);
    let mut line = number(c, "width") * 0.55;
    if style == "pulse" {
        line *= 0.75 + 0.45 * pulse
    }
    let inset = line * 0.65 + 3.;
    let width = f32::from(b.size.width) - 2. * inset;
    let height = f32::from(b.size.height) - 2. * inset;
    let radius = (line * 2.).clamp(10., 24.);
    let trail = number(c, "edgeTrail") / 100.;
    let total = 2. * (width + height);
    let steps = (total / (line * 0.35).max(1.)).ceil() as usize;
    // Trace the perimeter clockwise, rounding each corner before painting the moving trail.
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        let p = t * total;
        let (x, y) = if p < width {
            (p, 0.)
        } else if p < width + height {
            (width, p - width)
        } else if p < width * 2. + height {
            (width * 2. + height - p, height)
        } else {
            (0., total - p)
        };
        let mut ink = color(&c["edge"]);
        let a = match style {
            "pulse" => 0.28 + 0.72 * pulse,
            "dash" => {
                if (p - phase * (line * 14.).max(50.)).rem_euclid((line * 3.3).max(10.))
                    < (line * 1.2).max(4.)
                {
                    0.55 + 0.45 * pulse
                } else {
                    0.
                }
            }
            "corner" => {
                if x.min(width - x) + y.min(height - y) < radius + 14. + pulse * 15. {
                    0.45 + 0.55 * pulse
                } else {
                    0.
                }
            }
            "rainbow" => {
                ink = hsla((t + 1. - phase).fract(), 0.9, 0.6, 1.);
                1.
            }
            _ => {
                let mut distance = (phase - t).rem_euclid(1.);
                if style == "dual" {
                    distance = distance.min((t + phase - 0.5).rem_euclid(1.))
                }
                (1. - distance / trail).max(0.)
            }
        };
        if a <= 0. {
            continue;
        }
        let center = (
            x.clamp(radius, width - radius),
            y.clamp(radius, height - radius),
        );
        let angle = (y - center.1).atan2(x - center.0);
        let at = b.origin
            + point(
                px(inset + center.0 + radius * angle.cos() - line / 2.),
                px(inset + center.1 + radius * angle.sin() - line / 2.),
            );
        w.paint_quad(
            fill(
                Bounds::new(at, size(px(line), px(line))),
                ink.opacity(a * number(c, "edgeOpacity") / 100.),
            )
            .corner_radii(px(line / 2.)),
        );
    }
}
