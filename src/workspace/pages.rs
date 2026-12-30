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
fn copy(text: String) -> impl Fn(&mut Settings, &mut Window, &mut Cx) -> Done {
    move |s, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        s.note("已复制");
        Ok(())
    }
}
impl Settings {
    pub(super) fn sidebar(&self, small: bool) -> Div {
        let u = &self.ui;
        let mut side = col()
            .bg(u.color(0xf1f4f9, 0x1c1c1e))
            .h_full()
            .w(px(if small { 156. } else { 176. }))
            .p(px(if small { 12. } else { 16. }))
            .child(
                row()
                    .gap_1()
                    .mt_1()
                    .mb(px(24.))
                    .ml(-px(4.))
                    .child(logo())
                    .child(bold("SNotice").text_size(px(if small { 17. } else { 19. }))),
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
                        .child(icon(format!("nav{i}"), 18.).text_color(if active {
                            rgb(0xffffff)
                        } else {
                            u.fg()
                        }))
                        .child(label),
                    move |s, w, cx| {
                        s.navigate(page, w, cx);
                        Ok(())
                    },
                )
                .when(active, |r| r.bg(rgb(0x2064df)).text_color(white()))
                .when(!active, |r| r.hover(|x| x.bg(rgba(0x4383dd22)))),
            );
        }
        let i = match strv(&self.cfg["appearance"]) {
            "light" => 1,
            "dark" => 2,
            _ => 0,
        };
        let next = (i + 1) % 3;
        let names = ["跟随系统", "浅色", "深色"];
        side.child(grow()).child(u.tool(
            format!("theme{i}"),
            format!("外观：{}，点击切换到{}", names[i], names[next]),
            move |s, _, _| s.save("appearance", json!(["system", "light", "dark"][next])),
        ))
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
                .child(u.switch(on ^ (k == "showNotifications"), move |s, _, _| {
                    if k != "autoLaunchOnLogin" {
                        return s.save(k, json!(!on));
                    }
                    let state = unsafe { prefs::login_item(i32::from(!on)) };
                    prefs::login_status(state);
                    s.cfg = prefs::current();
                    match state {
                        0 | 1 => Ok(()),
                        2 => Err("请在系统设置中批准登录项".into()),
                        _ => Err("请将应用移至应用程序目录后重试".into()),
                    }
                }))
        };
        col()
            .child(h2("通用设置"))
            .child(h3("应用").mt(px(30.)))
            .child(
                group()
                    .child(switch("登录时启动", "autoLaunchOnLogin"))
                    .child(switch("暂停接收所有触发", "showNotifications")),
            )
            .child(h3("通知通道"))
            .child(
                group()
                    .child(switch("闪屏", "showFlash"))
                    .child(switch("弹幕", "showBarrage"))
                    .child(switch("动画特效", "showAnimation"))
                    .child(switch("声音", "showSound")),
            )
            .child(h3("屏幕与预览"))
            .child(
                group()
                    .child(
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
                    )
                    .child(
                        row()
                            .h(px(60.))
                            .justify_between()
                            .child("菜单栏预览时长")
                            .child(
                                u.select(
                                    &self.cfg["previewSeconds"].to_string(),
                                    opts(&[("2", "2 秒"), ("4", "4 秒"), ("8", "8 秒")]),
                                    |s, k, _, _| {
                                        s.save("previewSeconds", json!(k.parse::<u64>().unwrap()))
                                    },
                                )
                                .w(px(92.)),
                            ),
                    ),
            )
    }
    fn filters(&self, logs: bool) -> Div {
        let u = &self.ui;
        let mut sources = opts(&[("", "全部来源")]);
        sources.extend(
            SOURCES
                .iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v.to_string())),
        );
        row()
            .mt(px(22.))
            .mb(px(12.))
            .gap_2()
            .when(!logs, |r| r.child(self.input("/search")))
            .child(
                u.select(strv(&self.data["source"]), sources, |s, k, _, _| {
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
                    |s, k, _, _| {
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
    fn status_error(&self, d: &Value) -> &'static str {
        if kind(d) == 3
            && d["enabled"] == true
            && arr(&self.runtime["hotkeyErrors"]).contains(&d["shortcut"])
        {
            "快捷键注册失败"
        } else if self.blocked(d) {
            "服务已停用"
        } else {
            ""
        }
    }
    fn tag(&self, d: &Value) -> Div {
        let name = strv(&self.linked(d)["name"]);
        let text = match kind(d) {
            3 => format!("快捷键 · {}", strv(&d["shortcut"])),
            2 if d["builtin"] == true => "内置 MQTT".into(),
            2 => format!("MQTT · {name}"),
            1 => format!("组播 · {name}"),
            _ => "HTTP".into(),
        };
        self.ui
            .small(text)
            .text_color(self.ui.accent())
            .bg(self.ui.tint())
            .rounded(px(4.))
            .px(px(7.))
            .max_w(px(200.))
            .truncate()
    }
    fn enable(&mut self, i: usize) -> Done {
        let mut hooks = self.cfg["hooks"].clone();
        hooks[i]["enabled"] = json!(hooks[i]["enabled"] != true);
        self.save("hooks", hooks)
    }
    pub(super) fn list(&self) -> Div {
        let u = &self.ui;
        let hooks = arr(&self.cfg["hooks"]);
        let paused = self.cfg["showNotifications"] == false;
        let mut page = col()
            .child(
                row()
                    .child(h2("触发器"))
                    .child(
                        u.tool(
                            if paused { "pause1" } else { "pause0" },
                            if paused {
                                "恢复全部"
                            } else {
                                "全局暂停"
                            },
                            move |s, _, _| s.save("showNotifications", json!(paused)),
                        )
                        .bg(u.group())
                        .text_color(u.accent()),
                    )
                    .child(
                        u.tool("plus", "新建触发器", |s, w, cx| {
                            s.navigate(Page::Pick, w, cx);
                            Ok(())
                        })
                        .bg(rgb(0x2064df))
                        .text_color(white()),
                    ),
            )
            .child(div().mt(px(14.)).text_color(u.quiet()).child(format!(
                "{} 个触发器　·　{} 个已启用{}",
                hooks.len(),
                hooks.iter().filter(|v| v["enabled"] == true).count(),
                if paused {
                    "　·　全局已暂停"
                } else {
                    ""
                }
            )))
            .child(self.filters(false));
        let search = strv(&self.data["search"]).to_lowercase();
        let mut count = 0;
        for (i, d) in hooks.iter().enumerate() {
            let enabled = d["enabled"] == true;
            let t = kind(d);
            if !self.matches(t, enabled) || !strv(&d["name"]).to_lowercase().contains(&search) {
                continue;
            }
            let last = arr(&self.logs)
                .iter()
                .find(|v| v["hook"] == d["id"])
                .map(|v| format!("最近请求 {}", strv(&v["time"])))
                .unwrap_or_else(|| "暂无调用".into());
            let warning = self.status_error(d);
            let mut meta = vec![];
            if !warning.is_empty() {
                meta.push(warning.into())
            }
            meta.push(effects(d));
            if t != 3 {
                meta.push(format!("{} 个字段", arr(&d["fields"]).len()))
            }
            meta.push(last);
            let detail = move |s: &mut Self, w: &mut Window, cx: &mut Cx| {
                s.navigate(Page::Detail(i), w, cx);
                Ok(())
            };
            let hover = u.hover();
            page = page.child(
                row()
                    .id(("hook", i))
                    .mx(-px(12.))
                    .my(px(3.))
                    .py(px(15.))
                    .px_3()
                    .rounded_lg()
                    .hover(move |r| r.bg(hover))
                    .child(
                        u.click(
                            row()
                                .flex_1()
                                .min_w_0()
                                .child(u.symbol(t, count, 46.))
                                .child(
                                    col()
                                        .flex_1()
                                        .gap(px(6.))
                                        .child(bold(strv(&d["name"]).to_owned()).text_size(px(16.)))
                                        .child(
                                            row()
                                                .gap_2()
                                                .flex_wrap()
                                                .child(self.tag(d))
                                                .child(u.small(meta.join(" · "))),
                                        ),
                                ),
                            detail,
                        ),
                    )
                    .child(u.switch(enabled, move |s, _, _| s.enable(i)))
                    .child(u.tool("edit", "编辑", move |s, w, cx| {
                        s.edit(Some(i), 0, None, false, w, cx)
                    }))
                    .child(u.tool("test", "接入与测试", detail)),
            );
            count += 1;
        }
        page.when(count == 0, |r| {
            r.child(u.empty(if hooks.is_empty() {
                "还没有触发器，创建第一个 HTTP 通知吧。"
            } else {
                "没有匹配的触发器"
            }))
        })
    }
    pub(super) fn pick(&self) -> Div {
        let u = &self.ui;
        let mut page = col()
            .child(
                u.button("‹ 我的触发器", back)
                    .bg(u.bg())
                    .px_0()
                    .mb_3()
                    .w(px(96.)),
            )
            .child(h2("新建触发器"))
            .child(h3("选择触发来源"));
        let descriptions = [
            "外部应用通过专属地址发送 POST 请求",
            "接收局域网设备发到指定组播地址的 UDP 消息",
            "使用内置或外部 MQTT 服务器，订阅消息主题",
            "在任意应用中按下全局快捷键，触发本机通知",
        ];
        for (t, name) in SOURCES.iter().enumerate() {
            let hover = u.hover();
            page = page.child(
                u.click(
                    row()
                        .mb_3()
                        .bg(u.group())
                        .rounded_lg()
                        .p(px(18.))
                        .child(u.symbol(t, 0, 46.))
                        .child(
                            col()
                                .flex_1()
                                .gap_1()
                                .child(bold(*name))
                                .child(div().text_color(u.quiet()).child(descriptions[t])),
                        )
                        .child(arrow(false)),
                    move |s, w, cx| s.edit(None, t, None, false, w, cx),
                )
                .hover(move |r| r.bg(hover)),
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
                        s.check("清空所有调用记录？", |s, _, _| {
                            s.logs = panel::ask(json!(["logs", true]))?;
                            Ok(())
                        });
                        Ok(())
                    })),
            )
            .child(self.filters(true))
            .child(self.records(None))
    }
    fn records(&self, hook: Option<&Value>) -> Div {
        let u = &self.ui;
        let mut list = col();
        let mut empty = true;
        for (i, l) in arr(&self.logs).iter().enumerate() {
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
            let name = arr(&self.cfg["hooks"])
                .iter()
                .find(|a| a["id"] == l["hook"])
                .map(|a| strv(&a["name"]))
                .unwrap_or(strv(&l["path"]));
            let id = format!("log-{}-{i}", l["time"]);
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
                                    .child(arrow(open))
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
                                    u.panel().child(format!(
                                        "{}\n{}",
                                        strv(&l["path"]),
                                        strv(&l["peer"])
                                    ))
                                };
                                r.child(format!(
                                    "{} · {} · {:.2} ms",
                                    strv(&l["method"]),
                                    l["code"],
                                    l["elapsed_ms"].as_f64().unwrap_or_default()
                                ))
                                .child(details)
                            }),
                        move |s, _, _| {
                            s.toggle(id.clone());
                            Ok(())
                        },
                    )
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
        let active = enabled && self.cfg["showNotifications"] != false && warning.is_empty();
        let mut page = col()
            .child(
                u.button("‹ 我的触发器", back)
                    .px_0()
                    .bg(u.bg())
                    .w(px(96.))
                    .mb_3(),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(h2(strv(&d["name"]).to_owned()))
                    .child(self.tag(d))
                    .child(
                        div()
                            .text_color(if active { u.ok() } else { u.quiet() })
                            .child(if active {
                                "● 等待触发"
                            } else if enabled && !warning.is_empty() {
                                warning
                            } else {
                                "Ⅱ 已暂停"
                            }),
                    )
                    .child(
                        u.button(if enabled { "暂停" } else { "启用" }, move |s, _, _| {
                            s.enable(i)
                        }),
                    )
                    .child(u.button("编辑", move |s, w, cx| {
                        s.edit(Some(i), 0, None, false, w, cx)
                    })),
            )
            .child(div().my_3().text_color(u.quiet()).child(format!(
                "{}　·　{}",
                effects(d),
                strv(&d["body"])
            )));
        if t != 3 {
            let builtin = t == 2 && d["builtin"] == true;
            let b = &self.cfg["services"]["broker"];
            let (label, address) = if t == 0 {
                (
                    "调用地址",
                    format!(
                        "http://{}/api/hooks/{}",
                        strv(&self.cfg["bind"])
                            .replace("0.0.0.0:", "127.0.0.1:")
                            .replace("[::]:", "[::1]:"),
                        strv(&d["id"])
                    ),
                )
            } else if builtin {
                (
                    "内置服务器 · 本机地址",
                    format!("mqtt://127.0.0.1:{}", b["port"]),
                )
            } else {
                (
                    if t == 1 {
                        "组播地址"
                    } else {
                        "外部 Broker 地址"
                    },
                    strv(&self.linked(d)["address"]).to_owned(),
                )
            };
            let example = payload(d);
            let cmd = if t == 0 {
                format!(
                    "curl {address} -H 'Content-Type: application/json' -d '{}'",
                    example.replace('\'', r"'\''")
                )
            } else {
                example.clone()
            };
            page = page
                .child(
                    row()
                        .my_3()
                        .child(grow().child(bold(label)))
                        .child(u.button("复制地址", copy(address.clone()))),
                )
                .child(
                    u.panel()
                        .font_family("Menlo")
                        .child(format!("{}{address}", if t == 0 { "POST  " } else { "" })),
                );
            if builtin {
                page = page.child(self.broker_info())
            }
            if t != 0 {
                page = page
                    .child(h3(if t == 1 {
                        "允许的来源"
                    } else {
                        "订阅主题"
                    }))
                    .child(
                        u.panel().child(
                            strv(if t == 1 {
                                &self.linked(d)["rule"]
                            } else {
                                &d["rule"]
                            })
                            .to_owned(),
                        ),
                    )
            }
            page = page.child(h3(if t == 0 {
                "请求字段 · application/json"
            } else {
                "消息字段 · JSON"
            }));
            if arr(&d["fields"]).is_empty() {
                page = page.child("无入参，发送空对象即可。")
            }
            for f in arr(&d["fields"]) {
                let required = f[2] == true;
                let ty = match strv(&f[3]) {
                    "number" => "数字",
                    "boolean" => "布尔值",
                    _ => "文本",
                };
                let fallback = if !required && !strv(&f[4]).is_empty() {
                    format!(" · 默认 {}", strv(&f[4]))
                } else {
                    String::new()
                };
                page = page.child(
                    row()
                        .py_3()
                        .child(grow().font_family("Menlo").child(strv(&f[0]).to_owned()))
                        .child(grow().text_color(u.quiet()).child(format!(
                            "{} · {ty}{fallback}",
                            if required { "必填" } else { "可选" }
                        )))
                        .child(grow().child(strv(&f[1]).to_owned())),
                );
            }
            page = page
                .child(
                    row()
                        .my_3()
                        .child(grow().child(bold("请求示例")))
                        .child(u.button(
                            if t == 0 {
                                "复制 cURL"
                            } else {
                                "复制消息体"
                            },
                            copy(cmd),
                        )),
                )
                .child(u.panel().mb_4().font_family("Menlo").child(example));
        }
        for (id, title) in [("simulate", "模拟触发"), ("recent", "调用记录")] {
            let open = self.expanded.contains(id);
            let mut panel = u.panel().my_1().child(u.click(
                row().child(arrow(open)).child(bold(title)),
                move |s, _, _| {
                    s.toggle(id.into());
                    Ok(())
                },
            ));
            if open && id == "recent" {
                panel = panel.child(self.records(Some(&d["id"])))
            } else if open {
                if matches!(t, 1 | 2) {
                    panel = panel.child(self.labeled(
                        if t == 1 {
                            "发送方 IPv4 地址"
                        } else {
                            "发布主题"
                        },
                        "/origin",
                    ))
                }
                if t != 3 {
                    panel = panel
                        .child(
                            row()
                                .my_3()
                                .child(grow().child(bold(
                                    [
                                        "POST 请求体 · JSON",
                                        "UDP 数据报 · JSON",
                                        "MQTT 消息体 · JSON",
                                    ][t],
                                )))
                                .child(
                                    u.button("错误示例", |s, w, cx| {
                                        s.reset_input(
                                            "/payload",
                                            r#"{"unexpected": true}"#.into(),
                                            w,
                                            cx,
                                        );
                                        Ok(())
                                    })
                                    .bg(u.bg()),
                                )
                                .child(
                                    u.button("恢复示例", move |s, w, cx| {
                                        s.reset_input(
                                            "/payload",
                                            payload(&s.cfg["hooks"][i]),
                                            w,
                                            cx,
                                        );
                                        s.result.clear();
                                        Ok(())
                                    })
                                    .bg(u.bg()),
                                ),
                        )
                        .child(self.input("/payload").flex_none());
                }
                panel = panel
                    .child(
                        row()
                            .mt_3()
                            .child(u.primary(
                                [
                                    "模拟 POST",
                                    "模拟接收组播",
                                    "模拟发布消息",
                                    "模拟按下快捷键",
                                ][t],
                                move |s, _, _| {
                                    if s.testing {
                                        return Ok(());
                                    }
                                    let origin = strv(&s.data["origin"]).trim();
                                    panel::ask(json!([
                                        "test",
                                        s.cfg["hooks"][i]["id"],
                                        s.data["payload"],
                                        if origin.is_empty() {
                                            "127.0.0.1"
                                        } else {
                                            origin
                                        }
                                    ]))?;
                                    s.testing = true;
                                    s.result = "正在测试…".into();
                                    Ok(())
                                },
                            ))
                            .child(u.small("通过本机通知通道测试")),
                    )
                    .child(self.result.clone());
            }
            page = page.child(panel);
        }
        page.child(
            row()
                .mt_4()
                .justify_between()
                .child(
                    u.button("删除", move |s, _, _| {
                        s.check(
                            format!("删除「{}」？", strv(&s.cfg["hooks"][i]["name"])),
                            move |s, w, cx| {
                                let mut v = s.cfg["hooks"].clone();
                                v.as_array_mut().unwrap().remove(i);
                                s.save("hooks", v)?;
                                back(s, w, cx)
                            },
                        );
                        Ok(())
                    })
                    .text_color(u.danger()),
                )
                .child(u.button("复制为新触发器", move |s, w, cx| {
                    s.edit(Some(i), 0, None, true, w, cx)
                })),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Value, json, payload};
    #[test]
    fn typed_example_omits_empty_fields() {
        let v = json!({"fields":[["a","1",true,"number"],["b","false",true,"boolean"],["empty","",false]]});
        assert_eq!(
            serde_json::from_str::<Value>(&payload(&v)).unwrap(),
            json!({"a":1,"b":false})
        );
    }
}
