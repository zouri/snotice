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
                        .when(active, |r| {
                            r.bg(u.selected())
                                .text_color(white())
                                .font_weight(FontWeight::MEDIUM)
                        })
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
                .when(!active, |r| r.hover(|r| r.bg(u.tint()))),
            );
        }
        let mut page = col()
            .child(row().child(h2("素材管理")).when(!sounds, |r| {
                r.child(u.button("停止预览", |_, _, _| {
                    panel::ask(json!(["stop"])).map(|_| ())
                }))
            }))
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
            )
            .hover(|r| r.underline()),
        )
    }

    pub(super) fn asset_users(&self, key: &str, id: &str) -> Div {
        let users = references(&self.cfg["hooks"], key, id);
        if users.is_empty() {
            return div();
        }
        let token = format!("refs:{key}:{id}");
        let open = self.expanded.contains(&token);
        let locked = if id.starts_with("custom:") {
            " · 引用中不可删除"
        } else {
            ""
        };
        col()
            .child(
                self.ui
                    .click(
                        row().gap_1().child(self.ui.arrow(open)).child(
                            self.ui
                                .small(format!("{} 个触发器{locked}", users.len()))
                                .text_color(self.ui.accent()),
                        ),
                        move |s, _, _| {
                            s.toggle(token.clone());
                            Ok(())
                        },
                    )
                    .hover(|r| r.underline()),
            )
            .when(open, |r| r.child(self.reference_links(&users)))
    }

    pub(super) fn reference_links(&self, users: &[&str]) -> Div {
        let mut links = row().gap_1().flex_wrap().min_w_0();
        for name in users {
            let label = self.ui.small((*name).to_owned()).max_w(px(210.)).truncate();
            if self.modal.is_none()
                && let Some(i) = arr(&self.cfg["hooks"])
                    .iter()
                    .position(|d| d["name"] == *name)
            {
                links = links.child(
                    self.ui
                        .click(
                            label.text_color(self.ui.accent()).py_1(),
                            move |s, w, cx| {
                                s.navigate(Page::Detail(i), w, cx);
                                Ok(())
                            },
                        )
                        .hover(|r| r.underline()),
                );
            } else {
                links = links.child(label);
            }
        }
        links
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
                let rule = json!({"name":"预览动画","enabled":true,"fields":[],"body":"","fx":[5],
                    "cfg":{"animation":preview}});
                panel::ask(json!(["sample", rule])).map(|_| ())
            }));
        let Some(f) = file else { return line };
        let file = f.to_owned();
        let title = name.to_owned();
        let count = references(&self.cfg["hooks"], "animation", &id).len();
        let mut actions = opts(&[
            ("reveal", "在 Finder 中显示"),
            ("rename", "重命名"),
            ("replace", "替换视频…"),
        ]);
        if count == 0 {
            actions.push(("asset-delete".into(), "删除动画…".into()));
        }
        line.child(
            u.more(actions, move |s, action, w, cx| match action.as_str() {
                "reveal" => media(json!(["animation-reveal", file])).map(|_| ()),
                "rename" => {
                    s.data["form"] =
                        json!({"animation":file,"rename":s.animations["names"][&file]});
                    s.bind("/form/rename", "动画名称", w, cx);
                    s.inputs["/form/rename"].update(cx, |i, cx| i.focus(w, cx));
                    Ok(())
                }
                "replace" => {
                    let file = file.clone();
                    let impact = if count == 0 {
                        String::new()
                    } else {
                        format!("关联的 {count} 个触发器将使用新视频。")
                    };
                    s.check(
                        "替换视频",
                        format!("替换“{title}”？{impact}"),
                        move |s, _, cx| {
                            s.import_media(MediaTab::Animations, Some(&file), cx);
                            Ok(())
                        },
                    );
                    Ok(())
                }
                "asset-delete" => s.remove_animation(&file),
                _ => Ok(()),
            }),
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
            "移到废纸篓",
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
