use super::*;
pub(super) fn effects(d: &Value) -> String {
    arr(&d["fx"])
        .iter()
        .filter_map(|v| EFFECTS.get(v.as_u64()? as usize).copied())
        .collect::<Vec<_>>()
        .join(" + ")
}
fn payload(d: &Value) -> String {
    let mut obj = json!({});
    for f in arr(&d["fields"]) {
        let value = strv(&f[1]);
        if value.trim().is_empty() {
            continue;
        }
        obj[strv(&f[0])] = if matches!(strv(&f[3]), "number" | "boolean") {
            serde_json::from_str(value.trim()).unwrap_or_default()
        } else {
            f[1].clone()
        };
    }
    serde_json::to_string_pretty(&obj).unwrap()
}
fn http_address(cfg: &Value, d: &Value) -> String {
    let bind = strv(&cfg["bind"]);
    let bind = if let Some(port) = bind.strip_prefix("0.0.0.0:") {
        format!("127.0.0.1:{port}")
    } else if let Some(port) = bind.strip_prefix("[::]:") {
        format!("[::1]:{port}")
    } else {
        bind.to_owned()
    };
    format!("http://{bind}/api/hooks/{}", strv(&d["id"]))
}

use crate::platform::request_example;

pub(super) fn copy(text: String) -> impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done {
    move |s, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        s.note("已复制");
        Ok(())
    }
}
impl Settings {
    pub(super) fn sidebar(&self) -> Div {
        let u = &self.ui;
        let extra = self.layout.sidebar - 156.;
        let mut side = col()
            .bg(u.color(0xf1f4f9, 0x1c1c1e))
            .h_full()
            .w(px(self.layout.sidebar))
            .p(px(12. + extra / 5.))
            .child(
                row()
                    .gap_1()
                    .mt_1()
                    .mb(px(24.))
                    .ml(-px(4.))
                    .child(logo())
                    .child(bold("SNotice").text_size(px(18.))),
            );
        for (i, label, page) in [
            (0, "触发器", Page::List),
            (1, "请求日志", Page::Logs),
            (4, "素材管理", Page::Library(MediaTab::Sounds)),
            (2, "通用设置", Page::General),
            (3, "服务设置", Page::Services),
        ] {
            let active = page == self.page
                || i == 4 && matches!(self.page, Page::Library(_))
                || i == 0 && matches!(self.page, Page::Edit(_) | Page::Detail(_) | Page::Pick);
            side = side.child(
                u.click(
                    row()
                        .gap_2()
                        .h(px(38.))
                        .px_3()
                        .rounded_md()
                        .mb_2()
                        .when(i == 2, |r| r.mt(px(20.)))
                        .when(active, |r| {
                            r.bg(u.selected())
                                .text_color(white())
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .child(icon(format!("nav{i}"), 18.).text_color(if active {
                            rgb(0xffffff)
                        } else {
                            u.fg()
                        }))
                        .child(label),
                    move |s, w, cx| {
                        if s.page != page && !(matches!(page, Page::Library(_)) && active) {
                            s.navigate(page, w, cx);
                        }
                        Ok(())
                    },
                )
                .id(("sidebar", i as usize))
                .when(!active, |r| r.hover(|x| x.bg(u.tint()))),
            );
        }
        let i = match strv(&self.cfg["appearance"]) {
            "light" => 1,
            "dark" => 2,
            _ => 0,
        };
        let next = (i + 1) % 3;
        let names = ["跟随系统", "浅色", "深色"];
        side.child(grow()).child(
            u.tool(
                format!("theme{i}"),
                format!("外观：{}，点击切换到{}", names[i], names[next]),
                move |s, w, cx| s.set_appearance(["system", "light", "dark"][next], w, cx),
            )
            .id("appearance")
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default()),
        )
    }
    pub(super) fn general(&self) -> Div {
        let u = &self.ui;
        let group = || col().bg(u.group()).rounded_lg().px_4().py_1();
        let switch = |title: &'static str, k: &'static str| {
            let on = self.cfg[k] == true;
            row()
                .h(px(46.))
                .justify_between()
                .child(title)
                .child(u.switch(on, move |s, _, _| {
                    if k != "autoLaunchOnLogin" {
                        return s.save(k, json!(!on));
                    }
                    let state = crate::platform::login_item(i32::from(!on));
                    prefs::login_status(state);
                    s.cfg = prefs::current();
                    match state {
                        0 | 1 => Ok(()),
                        2 => Err("请在系统设置中批准登录项".into()),
                        _ => Err("无法更新登录启动设置，请检查应用位置及系统权限".into()),
                    }
                }))
        };
        let desktop = crate::platform::desktop();
        let overlays = desktop.overlays();
        col()
            .child(h2("通用设置"))
            .child(h3("应用"))
            .child(
                group()
                    .when(desktop.login_startup(), |g| {
                        g.child(switch("登录时启动", "autoLaunchOnLogin"))
                    })
                    .child(switch("接收通知", "showNotifications")),
            )
            .child(h3("通知通道"))
            .child(
                group()
                    .when(overlays, |g| {
                        g.child(switch("闪屏", "showFlash"))
                            .child(switch("弹幕", "showBarrage"))
                            .child(switch("动画特效", "showAnimation"))
                    })
                    .child(switch("声音", "showSound")),
            )
            .when(overlays, |p| {
                p.child(h3("屏幕")).child(
                    group().child(
                        row()
                            .h(px(60.))
                            .justify_between()
                            .child("屏幕效果显示位置")
                            .child(
                                u.select(
                                    strv(&self.cfg["display"]),
                                    opts(&[
                                        ("primary", "主屏幕"),
                                        ("cursor", "鼠标所在屏幕"),
                                        ("all", "所有屏幕"),
                                    ]),
                                    |s, k, _, _| s.save("display", json!(k)),
                                )
                                .w(px(156.)),
                            ),
                    ),
                )
            })
    }
    fn filters(&self, logs: bool) -> Div {
        let u = &self.ui;
        let mut sources = opts(&[("", "全部来源")]);
        sources.extend(
            (if logs { SOURCES } else { SOURCE_TITLES })
                .iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v.to_string())),
        );
        row()
            .mt(px(16.))
            .mb(px(12.))
            .gap_2()
            .when(!logs, |r| r.child(self.input("/search")))
            .child(
                u.select(strv(&self.data["source"]), sources, move |s, k, _, _| {
                    if !logs {
                        s.scroll.set_offset(point(px(0.), px(0.)));
                    }
                    s.data["source"] = json!(k);
                    Ok(())
                })
                .bg(u.group())
                .border_0()
                .w(px(130.)),
            )
            .child(
                u.select(
                    strv(&self.data["filter"]),
                    if logs {
                        opts(&[("", "全部结果"), ("yes", "成功"), ("no", "失败")])
                    } else {
                        opts(&[("", "全部状态"), ("yes", "已启用"), ("no", "已停用")])
                    },
                    move |s, k, _, _| {
                        if !logs {
                            s.scroll.set_offset(point(px(0.), px(0.)));
                        }
                        s.data["filter"] = json!(k);
                        Ok(())
                    },
                )
                .bg(u.group())
                .border_0()
                .w(px(110.)),
            )
    }
    fn matches(&self, t: usize, yes: bool) -> bool {
        (self.data["source"] == "" || strv(&self.data["source"]).parse::<usize>() == Ok(t))
            && (self.data["filter"] == "" || (self.data["filter"] == "yes") == yes)
    }
    pub(super) fn linked(&self, d: &Value) -> &Value {
        let (key, id) = if kind(d) == 1 {
            ("groups", "groupId")
        } else {
            ("remotes", "remoteId")
        };
        arr(&self.cfg["services"][key])
            .iter()
            .find(|v| v["id"] == d[id])
            .unwrap_or(&Value::Null)
    }
    pub(super) fn blocked(&self, d: &Value) -> bool {
        match kind(d) {
            0 => self.cfg["httpOn"] == false,
            3 => false,
            2 if d["builtin"] == true => self.cfg["services"]["broker"]["on"] != true,
            _ => self.linked(d)["enabled"] == false,
        }
    }
    pub(super) fn compatibility_issue(&self, d: &Value) -> Option<&'static str> {
        crate::platform::desktop().compatibility_issue(
            d,
            &self.cfg,
            &self.audio.library,
            &self.animations,
        )
    }
    pub(super) fn status_error(&self, d: &Value) -> &str {
        if d["enabled"] == true
            && let Some(issue) = self.compatibility_issue(d)
        {
            return issue;
        }
        if kind(d) == 3
            && d["enabled"] == true
            && arr(&self.runtime["hotkeyErrors"]).contains(&d["shortcut"])
        {
            "快捷键注册失败"
        } else if self.blocked(d) {
            "服务已停用"
        } else if d["enabled"] == true && matches!(kind(d), 1 | 2) {
            let builtin = kind(d) == 2 && d["builtin"] == true;
            let id = if builtin {
                "builtin"
            } else {
                strv(&self.linked(d)["id"])
            };
            match self.runtime[id].as_str() {
                Some("运行中" | "监听中" | "已订阅") => "",
                Some(msg) => msg,
                None => "等待服务",
            }
        } else {
            ""
        }
    }
    fn enable(&mut self, i: usize) -> Done {
        let mut hooks = self.cfg["hooks"].clone();
        hooks[i]["enabled"] = json!(hooks[i]["enabled"] != true);
        self.save("hooks", hooks)
    }
    pub(super) fn list_header(&self) -> Div {
        let u = &self.ui;
        let hooks = arr(&self.cfg["hooks"]);
        let padding = px(self.layout.padding);
        let mut title = row().gap_2().child(h2("触发器").flex_none());
        if !hooks.is_empty() {
            let enabled = hooks.iter().filter(|d| d["enabled"] == true).count();
            title = title
                .child(u.small(format!("{enabled} / {} 已启用", hooks.len())))
                .child(grow())
                .when(self.cfg["showNotifications"] != false, |r| {
                    r.child(
                        u.tool("pause0", "暂停接收", |s, _, _| {
                            s.save("showNotifications", json!(false))
                        })
                        .bg(u.group()),
                    )
                })
                .child(u.add_trigger());
        }
        col()
            .px(padding)
            .pt(padding)
            .child(title)
            .when(!hooks.is_empty(), |r| {
                r.child(self.filters(false))
                    .border_b_1()
                    .border_color(u.color(0xe5e9ef, 0x3b4048))
            })
    }

    pub(super) fn list(&self) -> Div {
        let u = &self.ui;
        let hooks = arr(&self.cfg["hooks"]);
        if hooks.is_empty() {
            return col()
                .items_center()
                .pt(px(88.))
                .gap_4()
                .child(icon("nav0", 36.).text_color(u.quiet()))
                .child(section_title("还没有触发器"))
                .child(u.primary("新建触发器", |s, w, cx| {
                    s.navigate(Page::Pick, w, cx);
                    Ok(())
                }));
        }
        let search = strv(&self.data["search"]).trim().to_lowercase();
        let mut page = col();
        let mut empty = true;
        for (i, d) in hooks.iter().enumerate() {
            let enabled = d["enabled"] == true;
            let t = kind(d);
            if !self.matches(t, enabled) {
                continue;
            }
            let source = source_label(d, self.linked(d));
            let name = strv(&d["name"]);
            if !search.is_empty()
                && !name.to_lowercase().contains(&search)
                && !source.to_lowercase().contains(&search)
            {
                continue;
            }
            let last = arr(&self.logs).iter().find(|v| v["hook"] == d["id"]);
            let warning = self.status_error(d);
            let hover = u.hover();
            let mut fx = row().gap_2();
            for n in arr(&d["fx"])
                .iter()
                .filter_map(Value::as_u64)
                .map(|n| n as usize)
            {
                if EFFECTS.get(n).is_some() {
                    fx = fx.child(icon(format!("effect{n}"), 16.).text_color(u.quiet()));
                }
            }
            let summary = effects(d);
            let full_name = name.to_owned();
            let subtitle = source.clone();
            let info = col()
                .flex_1()
                .gap_1()
                .child(
                    row()
                        .gap_2()
                        .child(
                            section_title(name.to_owned())
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .when(!enabled, |r| r.text_color(u.quiet()))
                                .id(("trigger-name", i))
                                .tooltip(move |w, cx| Tooltip::new(full_name.clone()).build(w, cx)),
                        )
                        .when(enabled && !warning.is_empty(), |r| {
                            r.child(
                                u.small(warning.to_owned())
                                    .flex_none()
                                    .max_w(px(130.))
                                    .truncate()
                                    .text_color(u.status_color(warning))
                                    .id(("trigger-warning", i))
                                    .tooltip({
                                        let message = warning.to_owned();
                                        move |w, cx| Tooltip::new(message.clone()).build(w, cx)
                                    }),
                            )
                        })
                        .when_some(last, |r, log| {
                            r.child(
                                row()
                                    .gap_1()
                                    .child(icon("clock", 14.).text_color(u.quiet()))
                                    .child(u.small(strv(&log["time"]).to_owned()))
                                    .id(("last-call", i))
                                    .tooltip(|w, cx| Tooltip::new("最近调用").build(w, cx)),
                            )
                        }),
                )
                .child(
                    row()
                        .child(
                            u.small(source)
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .id(("trigger-source", i))
                                .tooltip(move |w, cx| Tooltip::new(subtitle.clone()).build(w, cx)),
                        )
                        .child(
                            fx.id(("trigger-effects", i))
                                .tooltip(move |w, cx| Tooltip::new(summary.clone()).build(w, cx)),
                        ),
                );
            page = page.child(
                row()
                    .id(("hook", i))
                    .relative()
                    .gap_2()
                    .mx(-px(10.))
                    .px(px(10.))
                    .rounded_lg()
                    .hover(move |r| r.bg(hover))
                    .when(!empty, |r| {
                        r.child(
                            div()
                                .absolute()
                                .top_0()
                                .left(px(62.))
                                .right(px(10.))
                                .h(px(1.))
                                .bg(u.color(0xe5e9ef, 0x3b4048)),
                        )
                    })
                    .child(
                        u.click(
                            row()
                                .h(px(76.))
                                .flex_1()
                                .min_w_0()
                                .pr_3()
                                .child(u.symbol(t, 40.).rounded_full())
                                .child(info),
                            move |s, w, cx| {
                                s.navigate(Page::Detail(i), w, cx);
                                Ok(())
                            },
                        ),
                    )
                    .child(u.switch(enabled, move |s, _, _| s.enable(i)))
                    .child(u.tool("edit", "编辑", move |s, w, cx| {
                        s.edit(Some(i), 0, None, false, w, cx)
                    }))
                    .child(u.tool("test", "模拟触发", move |s, w, cx| {
                        s.navigate(Page::Detail(i), w, cx);
                        s.jump("模拟触发", w, cx);
                        Ok(())
                    })),
            );
            empty = false;
        }
        page.when(empty, |r| {
            r.child(u.empty("没有匹配的触发器"))
                .child(
                    row()
                        .justify_center()
                        .child(u.button("清除筛选", |s, w, cx| {
                            s.data["source"] = json!("");
                            s.data["filter"] = json!("");
                            s.reset_input("/search", String::new(), w, cx);
                            Ok(())
                        })),
                )
        })
    }
    pub(super) fn pick(&self) -> Div {
        let u = &self.ui;
        let mut page = col().gap_2().child(self.field_label("触发方式", true));
        let descriptions = [
            "接收脚本或应用发送的 HTTP 请求。",
            "接收局域网内的组播消息。",
            "订阅指定服务器的消息主题。",
            "按下指定组合键时触发提醒。",
        ];
        for (t, name) in SOURCE_TITLES.into_iter().enumerate() {
            if t == 3 && !crate::platform::desktop().shortcuts() {
                continue;
            }
            let (notice, _) = source_choice(&self.cfg, t);
            let selected = self.drafts.source == t;
            let hover = u.hover();
            let pressed = u.tint();
            page = page.child(
                u.click(
                    row()
                        .px(px(12.))
                        .bg(u.group())
                        .h(px(76.))
                        .gap(px(16.))
                        .rounded_lg()
                        .child(u.symbol(t, 40.).rounded_full())
                        .child(
                            col()
                                .flex_1()
                                .gap_1()
                                .child(bold(name))
                                .child(u.small(descriptions[t])),
                        )
                        .when_some(notice, |r, text| {
                            r.child(u.small(text).text_color(u.warning()))
                        })
                        .when(selected, |r| r.bg(u.tint()))
                        .child(
                            row()
                                .size(px(18.))
                                .rounded_full()
                                .border_1()
                                .justify_center()
                                .border_color(if selected { u.accent() } else { u.line() })
                                .when(selected, |r| {
                                    r.child(div().size(px(10.)).rounded_full().bg(u.accent()))
                                }),
                        ),
                    move |s, _, _| {
                        s.drafts.source = t;
                        Ok(())
                    },
                )
                .hover(move |r| r.bg(hover))
                .active(move |r| r.bg(pressed)),
            );
        }
        page
    }
    pub(super) fn history(&self) -> Div {
        let u = &self.ui;
        col()
            .child(
                row()
                    .child(h2("请求日志"))
                    .child(u.tool("trash", "清空记录", |s, _, _| {
                        s.check("清空记录", "清空所有调用记录？", |s, _, _| {
                            s.logs = panel::ask(json!(["logs", true]))?;
                            s.log_request = None;
                            s.pending_logs = None;
                            s.expanded.retain(|key| !key.starts_with("log-"));
                            Ok(())
                        });
                        Ok(())
                    })),
            )
            .child(self.filters(true))
            .child(self.anchor_rows(self.records(None)))
    }
    fn records(&self, hook: Option<&Value>) -> Div {
        let u = &self.ui;
        let mut list = col();
        let mut empty = true;
        for l in arr(&self.logs) {
            let t = match strv(&l["method"]) {
                "MQTT" => 2,
                "UDP" => 1,
                "HOTKEY" => 3,
                _ => 0,
            };
            let good = (200..300).contains(&l["code"].as_u64().unwrap_or(0));
            if hook.is_some_and(|id| *id != l["hook"]) || hook.is_none() && !self.matches(t, good) {
                continue;
            }
            let path = strv(&l["path"]);
            let shortcut = (t == 3).then(|| crate::platform::desktop().shortcut_label(path));
            let path = shortcut.as_deref().unwrap_or(path);
            let name = arr(&self.cfg["hooks"])
                .iter()
                .find(|a| a["id"] == l["hook"])
                .map(|a| strv(&a["name"]))
                .unwrap_or(path);
            let id = format!("log-{}", l["id"]);
            let row_id = SharedString::from(id.clone());
            let open = self.expanded.contains(&id);
            empty = false;
            let hover = u.hover();
            list =
                list.child(
                    u.click(
                        col()
                            .mx(-px(10.))
                            .rounded_lg()
                            .py(px(15.))
                            .px(px(10.))
                            .child(
                                row()
                                    .child(u.arrow(open))
                                    .child(
                                        icon(if good { "circle-check" } else { "circle-x" }, 16.)
                                            .text_color(if good { u.ok() } else { u.danger() }),
                                    )
                                    .child(
                                        bold(if good { "成功" } else { "失败" })
                                            .text_color(if good { u.ok() } else { u.danger() }),
                                    )
                                    .child(grow().child(format!("{} · {name}", SOURCES[t])))
                                    .child(u.small(strv(&l["time"]).to_owned())),
                            )
                            .when(open, |r| {
                                let http = &l["http"];
                                let details = if http.is_object() {
                                    let mut panel = u.panel().gap_1();
                                    if let Some(reason) = http["reason"].as_str() {
                                        panel = panel.child(
                                            div()
                                                .text_color(u.danger())
                                                .child(format!("拒绝原因：{reason}")),
                                        );
                                    }
                                    panel.child(format!(
                                        "请求路径：{}\n来源地址：{}\nOrigin：{}\nUser-Agent：{}",
                                        strv(&http["path"]),
                                        strv(&l["peer"]),
                                        http["origin"].as_str().unwrap_or("未提供"),
                                        http["user_agent"].as_str().unwrap_or("未提供")
                                    ))
                                } else {
                                    u.panel().child(format!("{}\n{}", path, strv(&l["peer"])))
                                };
                                r.child(
                                    u.small(format!(
                                        "{} · {} · {:.2} ms",
                                        strv(&l["method"]),
                                        l["code"],
                                        l["elapsed_ms"].as_f64().unwrap_or_default()
                                    ))
                                    .mt_2()
                                    .ml(px(28.)),
                                )
                                .child(details.mt_2().ml(px(28.)))
                            }),
                        move |s, _, _| {
                            s.toggle(id.clone());
                            Ok(())
                        },
                    )
                    .id(row_id)
                    .hover(move |r| r.bg(hover)),
                );
        }
        list.when(empty, |r| r.child(u.empty("暂无调用记录")))
    }
    pub(super) fn init_detail(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        let d = &self.cfg["hooks"][i];
        let origin = match kind(d) {
            1 => strv(&self.linked(d)["rule"])
                .split([',', '/'])
                .next()
                .unwrap_or_default()
                .to_owned(),
            2 => strv(&d["rule"])
                .replace('+', "device")
                .replace('#', "event"),
            _ => String::new(),
        };
        self.data["payload"] = json!(payload(d));
        self.data["origin"] = json!(origin);
        self.bind("/payload", "", w, cx);
        self.bind("/origin", "", w, cx);
        self.expanded.insert("simulate".into());
    }
    pub(super) fn detail(&self, i: usize) -> Div {
        let u = &self.ui;
        let d = &self.cfg["hooks"][i];
        let t = kind(d);
        let enabled = d["enabled"] == true;
        let warning = self.status_error(d);
        let paused = self.cfg["showNotifications"] == false;
        let state = trigger_state(enabled, paused, warning);
        let color = if !enabled || (paused && warning.is_empty()) {
            u.quiet()
        } else if warning.is_empty() {
            u.ok()
        } else {
            u.status_color(warning)
        };
        let header = row()
            .child(u.symbol(t, 40.).rounded_full())
            .child(
                col()
                    .flex_1()
                    .gap_1()
                    .child(h2(strv(&d["name"]).to_owned()))
                    .child(
                        row()
                            .gap_2()
                            .flex_wrap()
                            .child(u.small(SOURCE_TITLES[t]))
                            .child(u.small(state.to_owned()).text_color(color)),
                    ),
            )
            .child(u.switch(enabled, move |s, _, _| s.enable(i)))
            .child(
                u.tool("edit", "编辑触发器", move |s, w, cx| {
                    s.edit(Some(i), 0, None, false, w, cx)
                })
                .bg(u.group()),
            )
            .child(u.more(
                opts(&[("duplicate", "复制为新触发器"), ("delete", "删除触发器")]),
                move |s, action, w, cx| {
                    if action == "duplicate" {
                        return s.edit(Some(i), 0, None, true, w, cx);
                    }
                    if action == "delete" {
                        s.check(
                            "删除触发器",
                            format!("删除「{}」？", strv(&s.cfg["hooks"][i]["name"])),
                            move |s, w, cx| {
                                let mut hooks = s.cfg["hooks"].clone();
                                hooks.as_array_mut().unwrap().remove(i);
                                s.save("hooks", hooks)?;
                                back(s, w, cx)
                            },
                        );
                    }
                    Ok(())
                },
            ));
        let mut effects_row = row().flex_1().min_w_0().flex_wrap().gap_3();
        for n in arr(&d["fx"])
            .iter()
            .filter_map(Value::as_u64)
            .map(|n| n as usize)
        {
            if let Some(label) = EFFECTS.get(n) {
                effects_row = effects_row.child(
                    row()
                        .gap_1()
                        .child(icon(format!("effect{n}"), 16.).text_color(u.quiet()))
                        .child(*label),
                );
            }
        }
        let mut page = col()
            .child(self.mark("接入信息", header))
            .child(self.connection(i, effects_row).mt_5());
        if t != 3 && !arr(&d["fields"]).is_empty() {
            page = page.child(self.field_table(d));
        }
        for (id, title) in [("simulate", "模拟触发"), ("recent", "调用记录")] {
            if t == 3 && id == "simulate" {
                continue;
            }
            let open = self.expanded.contains(id);
            let mut section = col()
                .mt_4()
                .border_t_1()
                .border_color(u.line())
                .pt_2()
                .child(
                    u.click(
                        row()
                            .h(px(36.))
                            .gap_2()
                            .rounded_md()
                            .child(u.arrow(open))
                            .child(section_title(title)),
                        move |s, _, _| {
                            s.toggle(id.into());
                            Ok(())
                        },
                    )
                    .hover(|r| r.bg(u.hover())),
                );
            if open {
                section = section.child(if id == "recent" {
                    self.records(Some(&d["id"]))
                } else {
                    self.simulation(i)
                });
            }
            page = page.child(self.mark(title, section));
        }
        page
    }

    fn connection(&self, i: usize, effects_row: Div) -> Div {
        let d = &self.cfg["hooks"][i];
        let u = &self.ui;
        let t = kind(d);
        let line = |label: &'static str| {
            row()
                .min_h(px(36.))
                .child(u.small(label).w(px(80.)).flex_none())
        };
        let body = strv(&d["body"]);
        let block = col()
            .bg(u.group())
            .rounded_lg()
            .px_4()
            .py_2()
            .when(t == 3, |r| {
                r.py_3().child(
                    self.mark(
                        "模拟触发",
                        line("组合键")
                            .mb_1()
                            .child(
                                row()
                                    .h(px(32.))
                                    .px_3()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(u.line())
                                    .bg(u.field())
                                    .child(
                                        bold(
                                            crate::platform::desktop()
                                                .shortcut_label(strv(&d["shortcut"])),
                                        )
                                        .text_size(px(16.)),
                                    ),
                            )
                            .child(self.simulate_button(i, "模拟触发").h(px(32.))),
                    ),
                )
            })
            .when(!body.trim().is_empty(), |r| {
                r.child(
                    line("通知正文")
                        .items_start()
                        .py_2()
                        .child(grow().child(body.to_owned())),
                )
            })
            .child(line("通知效果").child(effects_row));
        if t == 3 {
            return block;
        }
        let builtin = t == 2 && d["builtin"] == true;
        let broker = &self.cfg["services"]["broker"];
        let service = self.linked(d);
        let (label, address) = match t {
            0 => ("POST 地址", http_address(&self.cfg, d)),
            1 => ("组播地址", strv(&service["address"]).to_owned()),
            _ if builtin => ("内置服务器", format!("mqtt://127.0.0.1:{}", broker["port"])),
            _ => ("外部服务器", strv(&service["address"]).to_owned()),
        };
        let value = |text: String| {
            grow()
                .font_family(crate::platform::MONOSPACE)
                .text_size(px(13.))
                .child(text)
        };
        let command = (t == 0).then(|| request_example(&address, &payload(d)));
        let mut info = block.child(
            line(label)
                .child(value(address.clone()))
                .when(!address.is_empty(), |r| {
                    r.child(u.tool("copy", "复制地址", copy(address)))
                })
                .when_some(command, |r, cmd| {
                    r.child(u.button("复制终端命令", copy(cmd)))
                }),
        );
        if t == 0 {
            return info;
        }
        if builtin {
            let on = broker["on"] == true;
            if !on || broker["auth"] == true || broker["lan"] == true {
                info = info.child(
                    row()
                        .ml(px(92.))
                        .flex_wrap()
                        .gap_2()
                        .when(broker["auth"] == true, |r| r.child(u.small("已启用认证")))
                        .when(broker["lan"] == true, |r| {
                            r.child(u.small("局域网连接使用本机局域网 IP"))
                        })
                        .when(!on, |r| {
                            r.child(
                                u.button("启用内置服务器", |s, _, _| {
                                    s.toggle_service("broker", None)
                                })
                                .bg(u.bg()),
                            )
                        }),
                );
            }
        } else if !strv(&service["name"]).is_empty() {
            info = info.child(u.small(strv(&service["name"]).to_owned()).ml(px(92.)));
        }
        let (label, rule) = if t == 1 {
            ("允许来源", &service["rule"])
        } else {
            ("订阅主题", &d["rule"])
        };
        info.child(
            line(label)
                .child(value(strv(rule).to_owned()))
                .when(!strv(rule).is_empty(), |r| {
                    r.child(u.tool("copy", format!("复制{label}"), copy(strv(rule).to_owned())))
                }),
        )
    }

    fn field_table(&self, d: &Value) -> Div {
        let u = &self.ui;
        let fields = arr(&d["fields"]);
        let defaults = fields
            .iter()
            .any(|f| f[2] != true && !strv(&f[4]).is_empty());
        let mut table = col().mt_4().gap_2().child(
            row()
                .child(grow().child(u.small("字段名")))
                .child(u.small("类型").w(px(64.)))
                .child(u.small("必填").w(px(52.)))
                .child(grow().child(u.small("示例值")))
                .when(defaults, |r| r.child(grow().child(u.small("默认值")))),
        );
        for f in fields {
            let ty = match strv(&f[3]) {
                "number" => "数字",
                "boolean" => "布尔值",
                _ => "文本",
            };
            let required = f[2] == true;
            table = table.child(
                row()
                    .min_h(px(24.))
                    .child(
                        grow()
                            .font_family(crate::platform::MONOSPACE)
                            .text_size(px(13.))
                            .child(strv(&f[0]).to_owned()),
                    )
                    .child(div().w(px(64.)).child(ty))
                    .child(div().w(px(52.)).child(if required { "是" } else { "否" }))
                    .child(grow().child(strv(&f[1]).to_owned()))
                    .when(defaults, |r| {
                        r.child(grow().when(!required, |v| v.child(strv(&f[4]).to_owned())))
                    }),
            );
        }
        table
    }

    fn simulation(&self, i: usize) -> Div {
        let u = &self.ui;
        let d = &self.cfg["hooks"][i];
        let t = kind(d);
        let mut panel = col().gap_4().mt_2().ml_6();
        if matches!(t, 1 | 2) {
            panel = panel.child(self.form_input(
                if t == 1 {
                    "发送方 IPv4"
                } else {
                    "发布主题"
                },
                false,
                "/origin",
            ));
        }
        if t != 3 {
            panel = panel.child(
                col()
                    .gap_2()
                    .child(
                        row()
                            .gap_2()
                            .child(grow().child(if t == 0 {
                                "application/json"
                            } else {
                                "JSON 消息"
                            }))
                            .child(u.button("错误示例", |s, w, cx| {
                                s.reset_input("/payload", r#"{"unexpected": }"#.into(), w, cx);
                                s.result.clear();
                                Ok(())
                            }))
                            .child(u.button("恢复示例", move |s, w, cx| {
                                s.reset_input("/payload", payload(&s.cfg["hooks"][i]), w, cx);
                                s.result.clear();
                                Ok(())
                            }))
                            .child(u.button(
                                if t == 0 {
                                    crate::platform::COPY_REQUEST
                                } else {
                                    "复制消息体"
                                },
                                move |s, w, cx| {
                                    let body = strv(&s.data["payload"]);
                                    let text = if t == 0 {
                                        request_example(
                                            &http_address(&s.cfg, &s.cfg["hooks"][i]),
                                            body,
                                        )
                                    } else {
                                        body.to_owned()
                                    };
                                    copy(text)(s, w, cx)
                                },
                            )),
                    )
                    .child(self.input("/payload").flex_none()),
            );
        }
        panel
            .child(
                row()
                    .child(grow().child(u.small("仅本机模拟，不测试网络连接")))
                    .child(
                        self.simulate_button(i, ["模拟 POST", "模拟接收组播", "模拟发布消息"][t]),
                    ),
            )
            .when(!self.result.is_empty(), |r| {
                r.child(
                    div()
                        .text_color(if self.result.starts_with('2') {
                            u.ok()
                        } else {
                            u.danger()
                        })
                        .child(self.result.clone()),
                )
            })
    }
    fn simulate_button(&self, i: usize, label: &'static str) -> Stateful<Div> {
        self.ui.primary(
            if self.testing.is_some() {
                "测试中…"
            } else {
                label
            },
            move |s, _, cx| {
                if s.testing.is_some() {
                    return Ok(());
                }
                let origin = strv(&s.data["origin"]).trim();
                let request = json!([
                    "test",
                    s.cfg["hooks"][i]["id"],
                    s.data["payload"],
                    if origin.is_empty() {
                        "127.0.0.1"
                    } else {
                        origin
                    }
                ]);
                s.run_test(request, kind(&s.cfg["hooks"][i]) == 3, cx);
                Ok(())
            },
        )
    }

    fn run_test(&mut self, request: Value, shortcut: bool, cx: &mut Cx) {
        self.result.clear();
        let payload = self.data["payload"].clone();
        let origin = self.data["origin"].clone();
        self.testing = Some(cx.spawn(async move |weak, cx| {
            let mut result = cx
                .background_executor()
                .spawn(async move { panel::ask(request) })
                .await;
            while matches!(result, Ok(Value::Null)) {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                result = cx
                    .background_executor()
                    .spawn(async { panel::ask(json!(["test-result"])) })
                    .await;
            }
            let _ = weak.update(cx, |s, cx| {
                s.testing = None;
                if s.data["payload"] == payload && s.data["origin"] == origin {
                    let message = result.map_or_else(|e| e, |v| strv(&v).to_owned());
                    if shortcut {
                        s.note(message);
                    } else {
                        s.result = message;
                        s.expanded.insert("simulate".into());
                    }
                }
                s.read_logs(true, cx);
                cx.notify();
            });
        }));
    }
}
fn source_label(d: &Value, service: &Value) -> String {
    let t = kind(d);
    let detail = match t {
        3 => {
            return format!(
                "{} · {}",
                SOURCE_TITLES[t],
                crate::platform::desktop().shortcut_label(strv(&d["shortcut"]))
            );
        }
        2 if d["builtin"] == true => "内置服务器",
        1 | 2 => strv(&service["name"]),
        _ => "",
    };
    if detail.is_empty() {
        SOURCE_TITLES[t].to_owned()
    } else {
        format!("{} · {detail}", SOURCE_TITLES[t])
    }
}

pub(super) fn source_choice(cfg: &Value, t: usize) -> (Option<&'static str>, Option<usize>) {
    let services = &cfg["services"];
    let enabled = |list: &Value| arr(list).iter().position(|s| s["enabled"] == true);
    match t {
        0 if cfg["httpOn"] != true => (Some("HTTP 已关闭"), None),
        1 if arr(&services["groups"]).is_empty() => (Some("需添加组播地址"), None),
        1 => match enabled(&services["groups"]) {
            Some(i) => (None, Some(i)),
            None => (Some("组播已停用"), Some(0)),
        },
        2 if services["broker"]["on"] != true => match enabled(&services["remotes"]) {
            Some(i) => (None, Some(i)),
            None => (Some("需启用或添加服务器"), None),
        },
        _ => (None, None),
    }
}

fn trigger_state(enabled: bool, paused: bool, warning: &str) -> &str {
    if !enabled {
        "已停用"
    } else if !warning.is_empty() {
        warning
    } else if paused {
        "已暂停接收"
    } else {
        "等待触发"
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn list_sources_show_the_relevant_service_or_shortcut() {
        use super::source_label;
        let service = json!({"name":"办公室"});
        for (d, expected) in [
            (json!({"type":0}), "HTTP 请求"),
            (json!({"type":1}), "UDP 组播 · 办公室"),
            (json!({"type":2}), "MQTT 订阅 · 办公室"),
            (json!({"type":2,"builtin":true}), "MQTT 订阅 · 内置服务器"),
            (
                json!({"type":3,"shortcut":"⌥⌘N"}),
                if cfg!(windows) {
                    "全局快捷键 · Alt+Win+N"
                } else if cfg!(target_os = "linux") {
                    "全局快捷键 · Alt+Super+N"
                } else {
                    "全局快捷键 · ⌥⌘N"
                },
            ),
        ] {
            assert_eq!(source_label(&d, &service), expected);
        }
        assert_eq!(source_label(&json!({"type":1}), &Value::Null), "UDP 组播");
    }

    #[test]
    fn copied_request_uses_the_current_body_and_a_reachable_host() {
        let address = |bind| super::http_address(&json!({"bind":bind}), &json!({"id":"hook"}));
        assert_eq!(address("[::]:8888"), "http://[::1]:8888/api/hooks/hook");
        assert_eq!(address("10.0.0.0:80"), "http://10.0.0.0:80/api/hooks/hook");
        assert_eq!(
            super::request_example(&address("0.0.0.0:80"), r#"{"text":"it's ready"}"#),
            if cfg!(windows) {
                r#"Invoke-RestMethod -Method Post -Uri 'http://127.0.0.1:80/api/hooks/hook' -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes('{"text":"it''s ready"}'))"#
            } else {
                r#"curl 'http://127.0.0.1:80/api/hooks/hook' -H 'Content-Type: application/json' -d '{"text":"it'\''s ready"}'"#
            }
        );
    }
    #[test]
    fn global_resume_does_not_mask_service_or_rule_state() {
        use super::trigger_state;
        for paused in [true, false] {
            assert_eq!(trigger_state(false, paused, "服务已停用"), "已停用");
            assert_eq!(trigger_state(true, paused, "连接中"), "连接中");
        }
        assert_eq!(trigger_state(true, true, ""), "已暂停接收");
        assert_eq!(trigger_state(true, false, ""), "等待触发");
    }
    use super::{Value, json, payload};
    #[test]
    fn new_trigger_prefers_an_enabled_source() {
        let mut cfg = json!({"httpOn":false,"services":{"broker":{"on":false},"groups":[],"remotes":[{"enabled":false},{"enabled":true}]}});
        assert_eq!(super::source_choice(&cfg, 0), (Some("HTTP 已关闭"), None));
        assert_eq!(
            super::source_choice(&cfg, 1),
            (Some("需添加组播地址"), None)
        );
        assert_eq!(super::source_choice(&cfg, 2), (None, Some(1)));
        assert_eq!(super::source_choice(&cfg, 3), (None, None));
        cfg["services"]["groups"] = cfg["services"]["remotes"].clone();
        cfg["services"]["broker"]["on"] = json!(true);
        assert_eq!(super::source_choice(&cfg, 1), (None, Some(1)));
        assert_eq!(super::source_choice(&cfg, 2), (None, None));
        cfg["services"]["groups"][1]["enabled"] = json!(false);
        assert_eq!(super::source_choice(&cfg, 1), (Some("组播已停用"), Some(0)));
    }
    #[test]
    fn detail_ignores_unrelated_updates_without_filtering_shared_history() {
        let initial = json!([{"id":1,"hook":"a"}]);
        let other = json!([{"id":2,"hook":"b"},{"id":1,"hook":"a"}]);
        assert!(super::same_records(&initial, &other, Some(&json!("a"))));
        assert!(!super::same_records(&initial, &other, Some(&json!("b"))));
        assert!(!super::same_records(&initial, &other, None));
    }
    #[test]
    fn log_refresh_protects_reading_not_other_sections() {
        use super::Page;
        let mut expanded = std::collections::HashSet::from(["recent".to_string()]);
        assert!(!Page::Detail(0).defer_logs(false, &expanded));
        assert!(Page::Logs.defer_logs(true, &expanded));
        expanded.insert("log-19".into());
        assert!(Page::Logs.defer_logs(false, &expanded));
        assert!(Page::Detail(0).defer_logs(false, &expanded));
        assert!(!Page::List.defer_logs(true, &expanded));
    }
    #[test]
    fn typed_example_omits_empty_fields() {
        let v = json!({"fields":[["a","1",true,"number"],["b","false",true,"boolean"],["empty","",false]]});
        assert_eq!(
            serde_json::from_str::<Value>(&payload(&v)).unwrap(),
            json!({"a":1,"b":false})
        );
    }
}
