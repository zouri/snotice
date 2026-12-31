use super::*;
pub(super) use crate::{media::media, platform::pick};
use effects::Track;
use snotice_core::tones::{Builtin, DEFAULT_TONE};
#[derive(Default)]
pub(super) struct Audio {
    pub library: Value,
    pub loading: Option<Task<()>>,
    pub pending: Option<Instant>,
    pub duration: f64,
    playing: String,
    position: f64,
    length: f64,
    rename: String,
    trim: String,
    peaks: Option<Rc<Vec<f32>>>,
    zoom: f64,
    offset: f64,
    pan: bool,
    follow: bool,
}
fn import_matches(page: &Page, draft: u64, current: Option<u64>) -> bool {
    matches!(page, Page::Edit(_)) && current == Some(draft)
}
#[core::prelude::v1::test]
fn sound_import_is_bound_to_the_original_draft() {
    assert!(import_matches(&Page::Edit(None), 1, Some(1)));
    assert!(!import_matches(&Page::Edit(None), 1, Some(2)));
    assert!(!import_matches(&Page::List, 1, Some(1)));
    assert!(!import_matches(&Page::Edit(None), 1, None));
}
fn duration_label(value: &Value, loading: bool) -> String {
    value
        .as_f64()
        .map(time)
        .unwrap_or_else(|| if loading { "读取中…" } else { "不可用" }.into())
}
#[core::prelude::v1::test]
fn pending_duration_is_not_zero() {
    assert_eq!(duration_label(&Value::Null, true), "读取中…");
    assert_eq!(duration_label(&Value::Null, false), "不可用");
    assert_eq!(duration_label(&json!(1.5), false), "0:01.500");
}
fn time(n: f64) -> String {
    format!("{}:{:06.3}", n as u64 / 60, n % 60.)
}
fn seconds(n: f64, duration: f64) -> String {
    let ms = if n >= duration {
        (duration * 1000.).ceil()
    } else {
        (n * 1000.).round()
    };
    (ms / 1000.).to_string()
}
impl Audio {
    fn span(&self) -> f64 {
        self.duration / self.zoom.max(1.)
    }
    fn pan_to(&mut self, left: f64) {
        self.offset = left.clamp(0., self.duration - self.span())
    }
    fn zoom(&mut self, scale: f64, selection: [f64; 2]) {
        let center = if self.zoom <= 1. {
            (selection[0] + selection[1]) * 0.5
        } else {
            self.offset + self.span() * 0.5
        };
        self.zoom = (self.zoom * scale).clamp(1., 32.);
        self.pan = self.zoom > 1.;
        self.pan_to(center - self.span() * 0.5);
    }
}
impl Settings {
    pub(super) fn stop_playback(&mut self) {
        if !self.audio.playing.is_empty() {
            let _ = panel::ask(json!(["preview-tone", null]));
            self.audio.playing.clear()
        }
    }
    pub(super) fn stop_audio(&mut self) {
        self.stop_playback();
        self.audio.trim.clear();
        self.audio.rename.clear();
        self.audio.peaks = None;
        self.audio.pending = None;
    }
    pub(super) fn audio_tick(&mut self, cx: &mut Cx) {
        if self
            .audio
            .pending
            .is_some_and(|t| t.elapsed().as_millis() >= 180)
        {
            self.audio.pending = None;
            if matches!(self.page, Page::Edit(_))
                && self.expanded.contains("fx4")
                && let Err(e) = self.listen()
            {
                self.note(e);
                cx.notify()
            }
        }
        if !self.audio.playing.is_empty() {
            let pos = panel::ask(json!(["tone-position", null]))
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(-1.);
            if pos < 0. {
                self.audio.playing.clear()
            } else {
                self.audio.position = pos;
                if self.audio.playing.strip_prefix("custom:") == Some(self.audio.trim.as_str())
                    && self.audio.follow
                    && self.audio.zoom > 1.
                    && self.drag.is_none()
                {
                    let at = self.clip()[0] + pos;
                    let a = &mut self.audio;
                    if at < a.offset || at > a.offset + a.span() {
                        a.pan_to(at - a.span() * 0.1)
                    }
                }
            }
            cx.notify()
        }
    }
    fn listen(&mut self) -> Done {
        self.audio.pending = None;
        let cfg = &self.data["d"]["cfg"];
        panel::ask(
            json!(["sample",{"name":"试听","enabled":true,"fields":[],"body":"","fx":[4],"cfg":{"tone":cfg["tone"],"volume":cfg["volume"]}}]),
        )?;
        Ok(())
    }
    pub(super) fn sound_controls(&self) -> Div {
        let u = &self.ui;
        let lib = &self.audio.library;
        let selected = strv(&self.data["d"]["cfg"]["tone"]);
        let mut choices: Vec<_> = Builtin::ALL
            .into_iter()
            .map(|b| (b.id().to_owned(), format!("内置 · {}", b.name())))
            .collect();
        for kind in ["system", "custom"] {
            for f in arr(&lib[kind]).iter().map(strv) {
                let name = if kind == "custom" {
                    format!("自定义 · {}", strv(&lib["names"][f]))
                } else {
                    f.rsplit_once('.').map_or(f, |v| v.0).to_owned()
                };
                choices.push((format!("{kind}:{f}"), name))
            }
        }
        if !choices.iter().any(|(k, _)| k == selected) {
            choices.push((selected.into(), format!("{selected}（文件缺失）")))
        }
        row()
            .child(self.effect_label("提示音", 90.))
            .child(
                u.select(selected, choices, |s, k, _, _| {
                    s.data["d"]["cfg"]["tone"] = json!(k);
                    s.listen()
                })
                .flex_1()
                .min_w_0(),
            )
            .child(
                u.button("导入音频…", |s, _, cx| {
                    s.audio.pending = None;
                    let draft = s.inputs["/d/name"].entity_id().as_u64();
                    let rx = pick(MediaTab::Sounds, None);
                    cx.spawn(async move |weak, cx| {
                        let Ok((success, file)) = rx.recv().await else {
                            return;
                        };
                        let _ = weak.update(cx, |s, cx| {
                            if !import_matches(
                                &s.page,
                                draft,
                                s.inputs.get("/d/name").map(|i| i.entity_id().as_u64()),
                            ) {
                                return;
                            }
                            if success {
                                s.data["d"]["cfg"]["tone"] = json!(format!("custom:{file}"));
                                match media(json!(["list", false])) {
                                    Ok(library) => {
                                        s.audio.loading = None;
                                        s.audio.library = library;
                                        if let Err(e) = s.listen() {
                                            s.note(e)
                                        }
                                    }
                                    Err(e) => s.note(e),
                                }
                            } else {
                                s.note(file)
                            }
                            cx.notify()
                        });
                    })
                    .detach();
                    Ok(())
                })
                .bg(u.bg()),
            )
            .child(
                u.button("管理", |s, _, cx| {
                    s.audio.pending = None;
                    panel::ask(json!(["preview-tone", null]))?;
                    s.refresh_library(cx)?;
                    s.modal = Some(Modal::Sounds);
                    Ok(())
                })
                .bg(u.bg()),
            )
    }
    pub(super) fn refresh_library(&mut self, cx: &mut Cx) -> Done {
        self.stop_audio();
        self.audio.loading = None;
        self.audio.library = media(json!(["list", false]))?;
        if arr(&self.audio.library["custom"]).is_empty() {
            return Ok(());
        }
        self.audio.loading = Some(cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async { media(json!(["list", true])) })
                .await;
            let _ = weak.update(cx, |s, cx| {
                s.audio.loading = None;
                match result {
                    Ok(mut details) => {
                        s.audio.library["durations"] = details["durations"].take();
                        s.audio.library["clips"] = details["clips"].take();
                    }
                    Err(e) => s.note(e),
                }
                cx.notify();
            });
        }));
        Ok(())
    }
    pub(super) fn rename_sound(&mut self, cx: &mut Cx) -> Done {
        media(json!([
            "rename",
            self.audio.rename,
            self.data["form"]["rename"]
        ]))?;
        self.refresh_library(cx)
    }
    fn remove_sound(&mut self, f: &str) -> Done {
        let tone = format!("custom:{f}");
        if !library::references(&self.cfg["hooks"], "tone", &tone).is_empty() {
            return Err("请先为使用此音频的触发器更换提示音并保存。".into());
        }
        self.stop_audio();
        let f = f.to_owned();
        self.check(
            "移到回收站",
            format!(
                "将“{}”移到回收站？原始音频文件不会被删除。",
                strv(&self.audio.library["names"][&f])
            ),
            move |s, _, cx| {
                media(json!(["delete", f]))?;
                if s.data["d"]["cfg"]["tone"] == tone {
                    s.data["d"]["cfg"]["tone"] = json!(DEFAULT_TONE)
                }
                s.refresh_library(cx)
            },
        );
        Ok(())
    }
    fn play_file(&mut self, id: &str) -> Done {
        let stop = self.audio.playing == id;
        self.stop_playback();
        if stop {
            return Ok(());
        }
        let clip = if id.strip_prefix("custom:") == Some(self.audio.trim.as_str()) {
            Some(self.valid_clip()?)
        } else {
            None
        };
        let result = panel::ask(json!([
            "preview-tone",
            id,
            self.data["d"]["cfg"]["volume"].as_u64().unwrap_or(20),
            clip
        ]))?;
        self.audio.length = result.as_f64().unwrap_or(1.);
        self.audio.position = 0.;
        self.audio.playing = id.to_owned();
        self.audio.follow = true;
        Ok(())
    }
    pub(super) fn seek(&mut self, ratio: f64) {
        if !self.audio.playing.is_empty() {
            self.audio.position = ratio * self.audio.length;
            let _ = panel::ask(json!(["tone-position", self.audio.position]));
        }
    }
    pub(super) fn sound_manager(&self) -> Div {
        let u = &self.ui;
        let a = &self.audio;
        let lib = &a.library;
        let standalone = self.page == Page::Library(MediaTab::Sounds);
        let mut root = col().gap_3().when(!standalone, |root| {
            root.child(
                row()
                    .child(h2("自定义提示音"))
                    .child(u.button("完成", |s, _, _| {
                        s.close_modal();
                        Ok(())
                    })),
            )
        });
        if arr(&lib["custom"]).is_empty() {
            return root.child(u.small("暂无自定义提示音"));
        }
        for f in arr(&lib["custom"]).iter().map(strv) {
            let name = strv(&lib["names"][f]);
            let id = format!("custom:{f}");
            let playing = a.playing == id;
            if a.rename == f {
                root = root.child(
                    row()
                        .child(self.input("/form/rename"))
                        .child(u.button("取消", |s, _, _| {
                            s.stop_audio();
                            Ok(())
                        }))
                        .child(u.primary("保存", |s, _, cx| s.rename_sound(cx))),
                );
                continue;
            }
            let users = library::references(&self.cfg["hooks"], "tone", &id);
            let clip = &lib["clips"][f];
            let mut info = col().flex_1().child(bold(name.to_owned()).truncate());
            if let (Some(start), Some(end)) = (clip[0].as_f64(), clip[1].as_f64()) {
                info = info.child(u.small(format!("{} 至 {}", time(start), time(end))))
            }
            let file = f.to_owned();
            let trim = file.clone();
            let mut line = row()
                .gap_2()
                .child(
                    u.tool(
                        if playing { "square" } else { "pause1" },
                        if playing { "停止" } else { "试听" },
                        move |s, _, _| s.play_file(&id),
                    )
                    .text_color(u.accent()),
                )
                .child(info)
                .child(u.small(duration_label(&lib["durations"][f], a.loading.is_some())));
            if a.trim != f {
                let mut actions = opts(&[("rename", "重命名")]);
                if standalone {
                    actions.push(("reveal".into(), "显示所在位置".into()));
                }
                if users.is_empty() {
                    actions.push(("asset-delete".into(), "删除提示音…".into()));
                }
                line = line
                    .when(a.loading.is_none(), |line| {
                        line.child(
                            u.button("裁剪", move |s, w, cx| s.begin_trim(trim.clone(), w, cx)),
                        )
                    })
                    .child(
                        u.more(actions, move |s, action, w, cx| match action.as_str() {
                            "reveal" => media(json!(["reveal", file])).map(|_| ()),
                            "rename" => {
                                s.stop_audio();
                                s.audio.rename = file.clone();
                                s.data["form"]["rename"] = s.audio.library["names"][&file].clone();
                                s.bind("/form/rename", "提示音名称", w, cx);
                                s.inputs["/form/rename"].update(cx, |i, cx| i.focus(w, cx));
                                Ok(())
                            }
                            "asset-delete" => s.remove_sound(&file),
                            _ => Ok(()),
                        }),
                    );
            }
            root = root.child(line);
            if playing {
                root = root.child(
                    row()
                        .child(u.small(time(a.position)))
                        .child(self.slider(Track::Seek, a.position / a.length)),
                )
            }
            if a.trim == f {
                root = root.child(self.trim_editor())
            }
        }
        root
    }
    pub(super) fn builtin_sounds(&self) -> Div {
        self.sound_rows(
            Builtin::ALL
                .into_iter()
                .map(|tone| (tone.id().to_owned(), tone.name())),
        )
    }
    pub(super) fn system_sounds(&self) -> Div {
        self.sound_rows(
            arr(&self.audio.library["system"])
                .iter()
                .map(strv)
                .map(|f| (format!("system:{f}"), f.rsplit_once('.').map_or(f, |v| v.0))),
        )
    }
    fn sound_rows<'a>(&self, sounds: impl Iterator<Item = (String, &'a str)>) -> Div {
        let mut list = col().gap_2();
        for (id, name) in sounds {
            let playing = self.audio.playing == id;
            list = list.child(
                row()
                    .child(
                        self.ui
                            .tool(
                                if playing { "square" } else { "pause1" },
                                if playing { "停止" } else { "试听" },
                                move |s, _, _| s.play_file(&id),
                            )
                            .text_color(self.ui.accent()),
                    )
                    .child(bold(name.to_owned()).flex_1()),
            );
        }
        list
    }
    fn begin_trim(&mut self, file: String, w: &mut Window, cx: &mut Cx) -> Done {
        self.stop_audio();
        let a = &mut self.audio;
        let duration = a.library["durations"][&file]
            .as_f64()
            .filter(|v| *v > 0.)
            .ok_or("无法读取音频时长")?;
        let clip = &a.library["clips"][&file];
        self.data["form"] = json!({"start":seconds(clip[0].as_f64().unwrap_or(0.),duration),"end":seconds(clip[1].as_f64().unwrap_or(duration),duration)});
        a.trim = file.clone();
        a.duration = duration;
        a.offset = 0.;
        a.zoom = 1.;
        a.pan = false;
        a.follow = true;
        self.bind("/form/start", "", w, cx);
        self.bind("/form/end", "", w, cx);
        let read = cx.background_executor().spawn({
            let f = file.clone();
            async move { crate::media::waveform(&f) }
        });
        cx.spawn(async move |weak, cx| {
            let result = read.await;
            let _ = weak.update(cx, |s, cx| {
                if s.audio.trim != file {
                    return;
                }
                match result {
                    Ok(v) => s.audio.peaks = Some(Rc::new(v)),
                    Err(e) => {
                        s.note(e);
                        s.audio.peaks = Some(Rc::new(vec![]))
                    }
                }
                cx.notify()
            });
        })
        .detach();
        Ok(())
    }
    fn clip(&self) -> [f64; 2] {
        ["start", "end"].map(|k| {
            strv(&self.data["form"][k])
                .parse::<f64>()
                .unwrap_or_default()
                .clamp(0., self.audio.duration)
        })
    }
    fn valid_clip(&self) -> std::result::Result<[f64; 2], String> {
        let c = self.clip();
        let limit = (self.audio.duration * 1000.).ceil() / 1000.;
        if c[1] <= c[0]
            || ["start", "end"].iter().any(|k| {
                !strv(&self.data["form"][*k])
                    .parse::<f64>()
                    .is_ok_and(|n| (0.0..=limit).contains(&n))
            })
        {
            return Err("请检查裁剪起止时间".into());
        }
        Ok(c)
    }
    pub(super) fn set_time(&mut self, key: &str, n: f64, w: &mut Window, cx: &mut Cx) {
        self.stop_playback();
        let a = &mut self.audio;
        let v = n.clamp(0., a.duration);
        if a.zoom > 1. && (v < a.offset || v > a.offset + a.span()) {
            a.pan_to(v - a.span() * 0.5)
        }
        let text = seconds(v, a.duration);
        self.reset_input(&format!("/form/{key}"), text, w, cx)
    }
    pub(super) fn wave_anchor(&self, ratio: f64, width: f64) -> (f64, i8) {
        let a = &self.audio;
        if a.trim.is_empty() {
            return (0., 0);
        }
        let [start, end] = self.clip();
        let at = a.offset + ratio * a.span();
        let gap = 8. * a.span() / width;
        (
            a.offset,
            if (at - start).abs() < gap {
                -1
            } else if (at - end).abs() < gap {
                1
            } else {
                0
            },
        )
    }
    pub(super) fn wave_drag(
        &mut self,
        ratio: f64,
        anchor: f64,
        offset: f64,
        edge: i8,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let a = &mut self.audio;
        let span = a.span();
        if a.pan && edge == 0 {
            a.pan_to(offset + (anchor - ratio) * span);
            a.follow = false;
            return;
        }
        let at = offset + span * ratio;
        let base = offset + span * anchor;
        let [start, end] = self.clip();
        match edge {
            -1 => self.set_time("start", at.min(end - 0.001), w, cx),
            1 => self.set_time("end", at.max(start + 0.001), w, cx),
            _ if (at - base).abs() >= 0.001 => {
                self.set_time("start", at.min(base), w, cx);
                self.set_time("end", at.max(base), w, cx)
            }
            _ => {}
        }
    }
    fn trim_editor(&self) -> Div {
        let a = &self.audio;
        let u = &self.ui;
        let clip = self.clip();
        let mut root = col().gap_2().child(
            row()
                .gap_1()
                .child(
                    u.tool("mouse-pointer-2", "拖选片段", |s, _, _| {
                        s.audio.pan = false;
                        Ok(())
                    })
                    .when(!a.pan, |r| r.bg(u.tint())),
                )
                .child(
                    u.tool("hand", "平移波形", |s, _, _| {
                        s.audio.pan = s.audio.zoom > 1.;
                        Ok(())
                    })
                    .when(a.pan, |r| r.bg(u.tint())),
                )
                .child(grow().child(u.small(format!(
                    "{} – {}",
                    time(a.offset),
                    time(a.offset + a.span())
                ))))
                .child(u.tool("zoom-out", "缩小", |s, _, _| {
                    s.audio.zoom(0.5, s.clip());
                    Ok(())
                }))
                .child(format!("{}×", a.zoom))
                .child(u.tool("zoom-in", "放大", |s, _, _| {
                    s.audio.zoom(2., s.clip());
                    Ok(())
                }))
                .child(u.tool("maximize-2", "显示完整波形", |s, _, _| {
                    s.audio.zoom(0., s.clip());
                    Ok(())
                })),
        );
        let peaks = a.peaks.clone();
        let ink = u.accent();
        let offset = a.offset / a.duration;
        let zoom = a.zoom;
        let frac = |t: f64| ((t - a.offset) / a.span()) as f32;
        let [left, right] = clip.map(frac);
        let head = (a.playing.strip_prefix("custom:") == Some(a.trim.as_str()))
            .then(|| frac(clip[0] + a.position));
        let wave = div()
            .h(px(96.))
            .w_full()
            .bg(u.group())
            .rounded_md()
            .overflow_hidden()
            .when(peaks.is_none(), |r| r.child(u.small("正在读取波形…")))
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, w, _| {
                        let Some(peaks) = peaks else { return };
                        let max = peaks.iter().copied().fold(0.001, f32::max);
                        let first = offset * peaks.len() as f64;
                        let step = peaks.len() as f64 / zoom / 256.;
                        for i in 0..256 {
                            let start = (first + step * i as f64) as usize;
                            let end =
                                ((first + step * (i + 1) as f64).ceil() as usize).min(peaks.len());
                            let peak = peaks
                                .get(start..end)
                                .unwrap_or_default()
                                .iter()
                                .copied()
                                .fold(0., f32::max);
                            let h = px(((peak / max).sqrt() * 42.).max(0.5));
                            w.paint_quad(fill(
                                Bounds::new(
                                    point(
                                        b.left() + b.size.width * (i as f32 / 256.),
                                        b.center().y - h,
                                    ),
                                    size(b.size.width / 340., h * 2.),
                                ),
                                ink,
                            ))
                        }
                        let x = |r: f32| b.left() + b.size.width * r;
                        if right > left {
                            w.paint_quad(fill(
                                Bounds::new(
                                    point(x(left), b.top()),
                                    size(b.size.width * (right - left), b.size.height),
                                ),
                                rgba(0x2675ed33),
                            ));
                            for at in [left, right] {
                                w.paint_quad(fill(
                                    Bounds::new(
                                        point(x(at) - px(2.), b.top()),
                                        size(px(4.), b.size.height),
                                    ),
                                    ink,
                                ))
                            }
                        }
                        if let Some(at) = head {
                            w.paint_quad(fill(
                                Bounds::new(point(x(at), b.top()), size(px(2.), b.size.height)),
                                rgb(0xf45736),
                            ))
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        root = root.child(self.draggable(wave, Track::Wave));
        for (i, (key, title)) in [("start", "起始"), ("end", "结束")].into_iter().enumerate() {
            root = root.child(
                row()
                    .child(title)
                    .child(self.slider(Track::Trim(key), clip[i] / a.duration))
                    .child(self.input(&format!("/form/{key}")).flex_none().w(px(95.)))
                    .child("秒"),
            )
        }
        root.child(
            row()
                .child(u.button("恢复全长", |s, w, cx| {
                    s.set_time("start", 0., w, cx);
                    s.set_time("end", s.audio.duration, w, cx);
                    Ok(())
                }))
                .child(grow().child(u.small(if self.valid_clip().is_ok() {
                    format!(
                        "片段 {} · 原长 {}",
                        time(clip[1] - clip[0]),
                        time(a.duration)
                    )
                } else {
                    "请检查起止时间".into()
                })))
                .child(u.button("取消", |s, _, _| {
                    s.stop_audio();
                    Ok(())
                }))
                .child(u.primary("保存裁剪", |s, _, cx| {
                    let clip = s.valid_clip()?;
                    s.stop_playback();
                    media(json!(["trim", s.audio.trim, clip]))?;
                    s.refresh_library(cx)
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Audio, seconds};

    #[test]
    fn zoom_and_pan_stay_inside_recording() {
        let mut audio = Audio {
            duration: 16.,
            zoom: 1.,
            ..Default::default()
        };
        audio.zoom(2., [10., 12.]);
        assert_eq!((audio.offset, audio.span()), (7., 8.));
        audio.pan_to(15.);
        assert_eq!(audio.offset, 8.);
        audio.zoom(64., [10., 12.]);
        assert_eq!(audio.zoom, 32.);
        audio.zoom(0., [10., 12.]);
        assert_eq!((audio.offset, audio.span(), audio.pan), (0., 16., false));
    }

    #[test]
    fn final_sample_is_not_trimmed_by_millisecond_rounding() {
        let duration = 1.65012;
        let end = seconds(duration, duration).parse::<f64>().unwrap();
        assert_eq!(end.min(duration), duration);
        assert_eq!(seconds(0.4193, duration), "0.419");
    }
}
