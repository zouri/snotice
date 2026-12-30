use super::*;
use crate::hooks::ANIMATIONS;
use std::sync::Arc;

struct Details {
    info: String,
    poster: Option<Arc<RenderImage>>,
}

#[derive(Default)]
pub(super) struct Library {
    details: HashMap<String, Details>,
    loading: Option<Task<()>>,
}

impl Library {
    pub(super) fn clear(&mut self, w: &mut Window) {
        self.loading = None;
        for item in self.details.drain().map(|(_, item)| item) {
            if let Some(image) = item.poster {
                let _ = w.drop_image(image);
            }
        }
    }
}

pub(super) fn references<'a>(hooks: &'a Value, key: &str, id: &str) -> Vec<&'a str> {
    let effect = if key == "tone" { json!(4) } else { json!(5) };
    arr(hooks)
        .iter()
        .filter(|d| arr(&d["fx"]).contains(&effect) && d["cfg"][key] == id)
        .map(|d| strv(&d["name"]))
        .collect()
}

impl Settings {
    pub(super) fn load_library(&mut self, tab: MediaTab, cx: &mut Cx) -> Done {
        if tab == MediaTab::Sounds {
            self.audio.library = media(json!(["list", true]))?;
            return Ok(());
        }
        self.animations = media(json!(["animation-files"]))?;
        let ids: Vec<_> = arr(&self.animations["custom"])
            .iter()
            .map(|f| format!("custom:{}", strv(f)))
            .chain(ANIMATIONS.iter().map(|(id, _)| id.to_string()))
            .collect();
        // Decode one still at a time, cancelling the queue when the user leaves the tab.
        self.library.loading = Some(cx.spawn(async move |weak, cx| {
            for id in ids {
                let (id, details) = cx
                    .background_executor()
                    .spawn(async move {
                        let info = media(json!(["animation-info", id]))
                            .map(|v| strv(&v).to_owned())
                            .unwrap_or_else(|_| "无法读取动画".into());
                        let poster = if id.starts_with("custom:") {
                            animations::poster(&id)
                        } else {
                            None
                        };
                        (id, Details { info, poster })
                    })
                    .await;
                if weak
                    .update(cx, |s, cx| {
                        if let Some(old) = s.library.details.insert(id, details)
                            && let Some(poster) = old.poster
                        {
                            cx.drop_image(poster, None);
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        Ok(())
    }

    fn import_media(&mut self, tab: MediaTab, replacement: Option<&str>, cx: &mut Cx) {
        self.stop_playback();
        let rx = sounds::pick(tab, replacement);
        let replacing = replacement.is_some();
        cx.spawn(async move |weak, cx| {
            let Ok((success, file)) = rx.recv().await else {
                return;
            };
            let _ = weak.update(cx, |s, cx| {
                if s.page != Page::Library(tab) {
                    return;
                }
                if !success {
                    s.note(file);
                    return cx.notify();
                }
                if let Err(e) = s.load_library(tab, cx) {
                    s.note(e);
                } else {
                    s.note(if replacing {
                        "已替换动画"
                    } else {
                        "已导入素材"
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn library_page(&self, tab: MediaTab) -> Div {
        let u = &self.ui;
        let sounds = tab == MediaTab::Sounds;
        let mut tabs = row().gap_1().p_1().rounded_lg().bg(u.group());
        for (key, label, icon_id) in [
            (MediaTab::Sounds, "提示音", "effect4"),
            (MediaTab::Animations, "动画特效", "effect5"),
        ] {
            let active = key == tab;
            tabs = tabs.child(
                u.click(
                    row()
                        .gap_2()
                        .justify_center()
                        .w(px(118.))
                        .h(px(32.))
                        .rounded_md()
                        .child(icon(icon_id, 16.).text_color(if active {
                            rgb(0xffffff)
                        } else {
                            u.fg()
                        }))
                        .child(label),
                    move |s, w, cx| {
                        if !active {
                            s.navigate(Page::Library(key), w, cx);
                        }
                        Ok(())
                    },
                )
                .when(active, |r| r.bg(rgb(0x2064df)).text_color(white()))
                .when(!active, |r| r.hover(|r| r.bg(rgba(0x4383dd22)))),
            );
        }
        let mut page =
            col()
                .child(h2("素材管理"))
                .child(row().mt_4().justify_between().child(tabs).child(u.primary(
                    if sounds {
                        "导入音频…"
                    } else {
                        "导入透明视频…"
                    },
                    move |s, _, cx| {
                        s.import_media(tab, None, cx);
                        Ok(())
                    },
                )));
        let group = || col().gap_3().bg(u.group()).rounded_lg().p_3();
        if sounds {
            return page
                .child(h3("自定义提示音"))
                .child(group().child(self.sound_manager()))
                .child(h3("系统提示音"))
                .child(group().child(self.system_sounds()));
        }
        let mut custom = group();
        let files = arr(&self.animations["custom"]);
        if files.is_empty() {
            custom = custom.child(u.small("暂无自定义动画"));
        }
        for file in files.iter().map(strv) {
            let name = strv(&self.animations["names"][file]);
            custom = custom.child(self.animation_row(format!("custom:{file}"), name));
        }
        let mut builtins = group();
        for (id, name) in ANIMATIONS {
            builtins = builtins.child(self.animation_row(id.into(), name));
        }
        page = page
            .child(h3("自定义动画"))
            .child(custom)
            .child(h3("内置动画"))
            .child(builtins);
        page.child(
            u.click(
                u.small("内置素材 · vinish.dev · CC BY 4.0")
                    .mt_3()
                    .text_color(u.accent()),
                |_, _, _| media(json!(["animation-credits"])).map(|_| ()),
            ),
        )
    }

    pub(super) fn asset_users(&self, key: &str, id: &str) -> Div {
        let users = references(&self.cfg["hooks"], key, id);
        div().min_w_0().when(!users.is_empty(), |r| {
            r.child(self.ui.small(format!("使用中：{}", users.join("、"))))
        })
    }

    fn animation_row(&self, id: String, name: &str) -> Div {
        let u = &self.ui;
        let file = id.strip_prefix("custom:");
        let details = self.library.details.get(&id);
        let source = if file.is_none() {
            Some(ImageSource::Resource(Resource::Embedded(id.clone().into())))
        } else {
            details
                .and_then(|d| d.poster.clone())
                .map(ImageSource::Render)
        };
        let thumb = row()
            .justify_center()
            .bg(rgb(0x182332))
            .rounded_md()
            .w(px(82.))
            .h(px(60.))
            .overflow_hidden()
            .when_some(source, |r, src| {
                r.child(img(src).size_full().object_fit(ObjectFit::Contain))
            });
        let mut line = row().gap_2().child(thumb);
        if file.is_some_and(|f| self.data["form"]["animation"] == f) {
            return line
                .child(self.input("/form/rename").flex_1())
                .child(u.button("取消", |s, _, _| {
                    s.close_modal();
                    Ok(())
                }))
                .child(u.primary("保存", |s, _, _| s.rename_animation()));
        }
        let info = col()
            .flex_1()
            .child(bold(name.to_owned()).truncate())
            .child(
                u.small(
                    details
                        .map(|d| d.info.clone())
                        .unwrap_or_else(|| "读取中…".into()),
                ),
            );
        let preview = id.clone();
        line = line
            .child(info.child(self.asset_users("animation", &id)))
            .child(u.tool("pause1", "预览动画", move |_, _, _| {
            panel::ask(
                json!(["sample",{"name":"预览动画","enabled":true,"fields":[],"body":"","fx":[5],
                    "cfg":{"animation":preview}}]),
            )
            .map(|_| ())
        }));
        let Some(f) = file else { return line };
        let file = f.to_owned();
        let rename = file.clone();
        let reveal = file.clone();
        let replace = file.clone();
        let title = name.to_owned();
        line.child(u.tool("folder", "在 Finder 中显示", move |_, _, _| {
            media(json!(["animation-reveal", reveal])).map(|_| ())
        }))
        .child(u.tool("edit", "重命名", move |s, w, cx| {
            s.data["form"] = json!({"animation":rename,"rename":s.animations["names"][&rename]});
            s.bind("/form/rename", "动画名称", w, cx);
            s.inputs["/form/rename"].update(cx, |i, cx| i.focus(w, cx));
            Ok(())
        }))
        .child(u.tool("replace", "替换视频", move |s, _, _| {
            let file = replace.clone();
            s.check(
                format!("替换“{title}”？所有引用它的触发器都将使用新视频。"),
                move |s, _, cx| {
                    s.import_media(MediaTab::Animations, Some(&file), cx);
                    Ok(())
                },
            );
            Ok(())
        }))
        .child(
            u.tool("trash", "删除", move |s, _, _| s.remove_animation(&file))
                .text_color(u.danger()),
        )
    }

    pub(super) fn rename_animation(&mut self) -> Done {
        let form = &self.data["form"];
        media(json!([
            "animation-rename",
            form["animation"],
            form["rename"]
        ]))?;
        self.animations = media(json!(["animation-files"]))?;
        self.close_modal();
        Ok(())
    }

    fn remove_animation(&mut self, file: &str) -> Done {
        let id = format!("custom:{file}");
        let users = references(&self.cfg["hooks"], "animation", &id);
        if !users.is_empty() {
            return Err(format!("请先更换这些触发器的动画：{}", users.join("、")));
        }
        let name = strv(&self.animations["names"][file]);
        let file = file.to_owned();
        self.check(
            format!("将“{name}”移到废纸篓？原始视频不会被删除。"),
            move |s, w, cx| {
                media(json!(["animation-delete", file]))?;
                s.library.clear(w);
                s.load_library(MediaTab::Animations, cx)
            },
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::references;
    use serde_json::json;

    #[test]
    fn only_selected_effects_reference_assets_even_for_paused_rules() {
        let hooks = json!([
            {"name":"a","fx":[4],"cfg":{"animation":"custom:a.mov","tone":"custom:t.wav"}},
            {"name":"b","enabled":false,"fx":[5],"cfg":{"animation":"custom:a.mov","tone":"custom:t.wav"}},
            {"name":"c","fx":[5],"cfg":{"animation":"custom:b.mov"}}
        ]);
        assert_eq!(references(&hooks, "animation", "custom:a.mov"), ["b"]);
        assert_eq!(references(&hooks, "tone", "custom:t.wav"), ["a"]);
        assert!(references(&hooks, "animation", "builtin:dragon").is_empty());
    }
}
