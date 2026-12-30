use super::*;
use pages::effects;

fn draft(t: usize, cfg: &Value, service: Option<usize>) -> Value {
    let mut d = json!({"name":"","enabled":true,"type":t,"fx":[0],"cfg":{},"fields":[]});
    let services = &cfg["services"];
    match t {
        1 => {
            d["fields"] = json!([["user", "小林", true], ["text", "晚上好！", true]]);
            d["body"] = json!("{user}：{text}");
            d["groupId"] = services["groups"][service.unwrap_or_default()]["id"].clone()
        }
        2 => {
            d["rule"] = json!("snotice/events");
            d["builtin"] = json!(service.is_none());
            d["fields"] = json!([["host", "web-01", true], ["cpu", "95", true]]);
            d["body"] = json!("{host} CPU 占用 {cpu}%");
            if let Some(i) = service {
                d["remoteId"] = services["remotes"][i]["id"].clone()
            }
        }
        3 => {
            d["shortcut"] = json!("⌥⌘N");
            d["body"] = json!("休息一下")
        }
        _ => {
            d["fields"] = json!([["project", "SNotice", true], ["version", "1.2.0", false]]);
            d["body"] = json!("{project} {version} 构建完成")
        }
    }
    d
}
fn normalize(d: &mut Value, cfg: &Value) {
    let c = &d["cfg"];
    let speed = c["speed"].as_f64().unwrap_or(6.);
    let mut defaults = json!({
        "seconds":4,"title":"","edge":"#2675ed","width":8,"edgeTime":2,"edgeTrail":20,
        "edgeStyle":cfg["defaultEdgeStyle"].as_str().unwrap_or("sweep"),
        "edgeOpacity":(cfg["defaultFlashEdgeOpacity"].as_f64().unwrap_or(0.92)*100.).round() as u64,
        "edgeSpeed":(200./c["edgeTime"].as_f64().unwrap_or(2.)).round() as u64,
        "fill":"#ff763d","opacity":16,"fillTime":2,"fillFrequency":1.5,
        "ink":"#ffdd59","fontFamily":"","fontWeight":"bold","strokeColor":"#000000","strokeWidth":1.5,
        "inkOpacity":(cfg["barrageOpacity"].as_f64().unwrap_or(1.)*100.).round() as u64,
        "barrageBackground":"#10212e","backgroundOpacity":93,"size":32,"lane":22,"line":"",
        "barrageTime":speed as u64,"scrollSpeed":(600./speed).round() as u64,
        "tone":"system:Glass.aiff","volume":20,"animation":crate::hooks::ANIMATIONS[0].0,
        "animationPosition":crate::hooks::ANIMATION_POSITIONS[0].0,
        "animationX":50,"animationY":50,"animationSnap":true,
        "animationSize":crate::hooks::DEFAULT_ANIMATION_SIZE,
        "animationOpacity":100,"animationRepeat":1,"animationInterval":0,"animationSpeed":100
    });
    if let Some(map) = c.as_object() {
        for (k, v) in map {
            if !v.is_null() && k != "speed" {
                defaults[k] = v.clone()
            }
        }
    }
    if let Some(tone) = c["tone"].as_u64() {
        defaults["tone"] = json!(match tone {
            440 => "system:Pop.aiff",
            880 => "system:Ping.aiff",
            _ => "system:Glass.aiff",
        })
    }
    d["cfg"] = defaults;
    for f in d["fields"].as_array_mut().unwrap() {
        *f = json!([
            f[0],
            f[1],
            f[2],
            f[3].as_str().unwrap_or("string"),
            strv(&f[4])
        ]);
    }
}
pub(super) fn sample(d: &Value) -> [String; 3] {
    let mut values = json!({});
    for f in arr(&d["fields"]) {
        values[strv(&f[0])] = if strv(&f[1]).trim().is_empty() && f[2] == false {
            f[4].clone()
        } else {
            f[1].clone()
        }
    }
    let fill = |v: &Value| crate::hooks::template(strv(v), &values).unwrap_or_default();
    let mut title = fill(&d["cfg"]["title"]);
    if title.is_empty() {
        title = strv(&d["name"]).trim().to_owned()
    }
    if title.is_empty() {
        title = "未命名触发器".into()
    }
    let body = fill(&d["body"]);
    let line = if strv(&d["cfg"]["line"]).trim().is_empty() {
        body.clone()
    } else {
        fill(&d["cfg"]["line"])
    };
    [title, body, line]
}

fn check_content(d: &Value) -> Result<(), (String, String)> {
    let mut at = (0, 0);
    let values = crate::hooks::checked_fields(d, None, &mut at).map_err(|e| {
        let (row, col) = at;
        (
            format!("/d/fields/{row}/{col}"),
            format!("第 {} 行：{e}", row + 1),
        )
    })?;
    for (effect, path) in [
        (None, "/d/body"),
        (Some(0), "/d/cfg/title"),
        (Some(3), "/d/cfg/line"),
    ] {
        if effect.is_none_or(|n| arr(&d["fx"]).contains(&json!(n))) {
            crate::hooks::template(
                d.pointer(&path[2..]).and_then(Value::as_str).unwrap_or(""),
                &values,
            )
            .map_err(|e| (path.into(), e))?;
        }
    }
    Ok(())
}

fn form_row(label: &'static str, control: impl IntoElement) -> Div {
    row()
        .items_start()
        .child(row().w(px(80.)).h(px(36.)).child(label))
        .child(grow().child(control))
}

impl Settings {
    pub(super) fn edit(
        &mut self,
        index: Option<usize>,
        t: usize,
        service: Option<usize>,
        copy: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Done {
        self.navigate(Page::Edit(index.filter(|_| !copy)), w, cx);
        let mut d = index
            .map(|i| self.cfg["hooks"][i].clone())
            .unwrap_or_else(|| draft(t, &self.cfg, service));
        normalize(&mut d, &self.cfg);
        if copy {
            d["name"] = json!(format!("{} 副本", strv(&d["name"])));
            d.as_object_mut().unwrap().remove("id");
        }
        self.expanded.insert(format!("fx{}", d["fx"][0]));
        self.data["d"] = d;
        self.drafts.editor = Some(self.data["d"].clone());
        self.data["copy"] = json!(copy);
        for (path, hint) in [
            (
                "/d/name",
                [
                    "例如：构建完成",
                    "例如：局域网消息",
                    "例如：服务器负载",
                    "例如：休息提醒",
                ][kind(&self.data["d"])],
            ),
            ("/d/body", ""),
            ("/d/cfg/title", "默认使用触发器名称"),
            ("/d/cfg/line", "默认使用通知内容"),
            ("/d/rule", "snotice/events"),
        ] {
            self.bind(path, hint, w, cx)
        }
        self.bind_fields(w, cx);
        self.init_effects(w, cx)?;
        Ok(())
    }
    fn bind_fields(&mut self, w: &mut Window, cx: &mut Cx) {
        self.drafts.error = None;
        self.inputs.retain(|k, _| !k.starts_with("/d/fields/"));
        for i in 0..arr(&self.data["d"]["fields"]).len() {
            for (j, hint) in [(0, "字段名"), (1, "示例值"), (4, "默认值")] {
                self.bind(&format!("/d/fields/{i}/{j}"), hint, w, cx)
            }
        }
    }
    pub(super) fn commit(&mut self, w: &mut Window, cx: &mut Cx) -> Done {
        let Page::Edit(i) = self.page else {
            return Ok(());
        };
        let mut d = self.data["d"].clone();
        let name = strv(&d["name"]).trim().to_owned();
        if name.is_empty() {
            return self.invalid("/d/name", "请输入触发器名称", w, cx);
        }
        let mut hooks = arr(&self.cfg["hooks"]).to_vec();
        if hooks
            .iter()
            .enumerate()
            .any(|(n, a)| i != Some(n) && a["name"] == name)
        {
            return self.invalid("/d/name", "这个名称已经存在", w, cx);
        }
        d["name"] = json!(name);
        d.as_object_mut().unwrap().remove("address");
        match kind(&d) {
            1 if self.linked(&d).is_null() => {
                return self.invalid("/d/source", "请选择或添加组播地址", w, cx);
            }
            2 => {
                if d["builtin"] == true {
                    d.as_object_mut().unwrap().remove("remoteId");
                } else if self.linked(&d).is_null() {
                    return self.invalid("/d/source", "请选择或添加外部 MQTT 服务器", w, cx);
                }
                d["rule"] = json!(strv(&d["rule"]).trim());
                let rule = strv(&d["rule"]);
                if rule.is_empty() || rule.len() > 1024 || !rumqttc::valid_filter(rule) {
                    return self.invalid(
                        "/d/rule",
                        "请填写有效的订阅主题（最多 1024 字节）",
                        w,
                        cx,
                    );
                }
            }
            _ => {
                d.as_object_mut().unwrap().remove("rule");
            }
        }
        if let Err((path, msg)) = check_content(&d) {
            if path == "/d/cfg/line" {
                self.expanded.insert("fx3".into());
            }
            if path.starts_with("/d/fields/") {
                self.expanded.remove("fields-hidden");
            }
            if path == "/d/cfg/title" {
                self.expanded.insert("fx0".into());
            }
            return self.invalid(&path, msg, w, cx);
        }
        let paused = d["enabled"] != true || self.cfg["showNotifications"] == false;
        let target = i.unwrap_or(hooks.len());
        if let Some(i) = i {
            hooks[i] = d
        } else {
            d["id"] = json!(uid());
            hooks.push(d)
        }
        if let Err(e) = self.save("hooks", Value::Array(hooks)) {
            return self.invalid(
                if kind(&self.data["d"]) == 3 {
                    "/d/source"
                } else {
                    "/d/effects"
                },
                e,
                w,
                cx,
            );
        }
        self.drafts.editor = None;
        self.navigate(Page::Detail(target), w, cx);
        let warning = self.status_error(&self.cfg["hooks"][target]);
        if !paused && !warning.is_empty() {
            self.note(format!("已保存 · {warning}"));
            return Ok(());
        }
        self.note(if self.cfg["showNotifications"] == false {
            "已保存 · 已暂停接收"
        } else if i.is_some() {
            "修改已保存"
        } else if paused {
            "已创建 · 已停用"
        } else {
            "已创建 · 等待触发"
        });
        Ok(())
    }
    fn source_form(&self, d: &Value) -> Div {
        let u = &self.ui;
        let t = kind(d);
        if t == 0 {
            let address = match d["id"].as_str() {
                Some(id) => format!("{}/api/hooks/{id}", strv(&self.cfg["bind"])),
                None => "创建后生成".to_owned(),
            };
            return form_row(
                "POST 地址",
                row()
                    .flex_wrap()
                    .min_h(px(36.))
                    .child(div().min_w_0().text_color(u.quiet()).child(address))
                    .when(self.cfg["httpOn"] == false, |r| {
                        r.child(
                            row()
                                .child(u.small("HTTP 服务已关闭").text_color(u.warning()))
                                .child(u.button("启用服务", |s, _, _| {
                                    s.toggle_service("http", None)
                                })),
                        )
                    }),
            );
        }
        if t == 3 {
            return form_row(
                "组合键",
                row().child(
                    u.click(
                        row()
                            .justify_center()
                            .border_1()
                            .border_color(if self.recording { u.accent() } else { u.line() })
                            .rounded_md()
                            .h(px(36.))
                            .w(px(168.))
                            .bg(if self.recording { u.tint() } else { u.field() })
                            .text_color(u.accent())
                            .child(bold(
                                if self.recording {
                                    "请按下组合键"
                                } else {
                                    strv(&d["shortcut"])
                                }
                                .to_owned(),
                            )),
                        |s, _, _| {
                            s.recording = true;
                            Ok(())
                        },
                    )
                    .hover(|r| r.bg(u.hover()).border_color(u.accent()))
                    .on_mouse_down_out({
                        let weak = self.ui.view.clone();
                        move |_, _, cx| {
                            let _ = weak.update(cx, |s, cx| {
                                if s.recording {
                                    s.recording = false;
                                    cx.notify()
                                }
                            });
                        }
                    }),
                ),
            );
        }
        let udp = t == 1;
        let builtin = !udp && d["builtin"] == true;
        let mut form = col().gap_2();
        if !udp {
            let mut choice = row().gap_0().bg(u.group()).p(px(3.)).rounded_lg();
            for (v, label) in [(true, "内置"), (false, "外部")] {
                let choose = move |s: &mut Settings, _: &mut Window, _: &mut Cx| {
                    let d = &mut s.data["d"];
                    d["builtin"] = json!(v);
                    if !v && d["remoteId"].is_null() {
                        d["remoteId"] = s.cfg["services"]["remotes"][0]["id"].clone()
                    }
                    Ok(())
                };
                choice = choice.child(
                    u.button(label, choose)
                        .w(px(76.))
                        .h(px(30.))
                        .when(v == builtin, |r| {
                            r.bg(u.field()).font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(v != builtin, |r| r.text_color(u.quiet())),
                );
            }
            form = form.child(row().child(choice));
        }
        if builtin {
            let broker = &self.cfg["services"]["broker"];
            let on = broker["on"] == true;
            let status = if on {
                self.runtime["builtin"].as_str().unwrap_or("等待服务")
            } else {
                "已关闭"
            };
            form = form.child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(format!("mqtt://127.0.0.1:{}", broker["port"]))
                    .child(u.small(status.to_owned()).text_color(if on {
                        u.status_color(status)
                    } else {
                        u.warning()
                    }))
                    .when(broker["auth"] == true, |r| r.child(u.small("已启用认证")))
                    .when(broker["lan"] == true, |r| {
                        r.child(u.small("允许局域网连接"))
                    })
                    .when(!on, |r| {
                        r.child(u.button("启用服务器", |s, _, _| {
                            s.toggle_service("broker", None)
                        }))
                    }),
            )
        } else {
            let (key, id, label) = if udp {
                ("groups", "groupId", "组播地址")
            } else {
                ("remotes", "remoteId", "外部服务器")
            };
            let v = self.linked(d);
            let service_index = arr(&self.cfg["services"][key])
                .iter()
                .position(|item| item["id"] == d[id]);
            let options = arr(&self.cfg["services"][key])
                .iter()
                .map(|a| (strv(&a["id"]).into(), strv(&a["name"]).into()))
                .collect::<Vec<_>>();
            let add = move |s: &mut Settings, w: &mut Window, cx: &mut Cx| {
                s.open_service(key, None, w, cx)
            };
            let action = format!("添加{label}");
            let selector = if options.is_empty() {
                row().child(u.button(action, add))
            } else {
                row()
                    .child(
                        u.select(
                            d[id].as_str().unwrap_or("请选择"),
                            options,
                            move |s, k, _, _| {
                                s.data["d"][id] = json!(k);
                                Ok(())
                            },
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(u.tool("plus", action, add))
            };
            form = form
                .child(selector)
                .when(v["enabled"] == false, |r| {
                    r.child(
                        row()
                            .child(u.small("已停用").text_color(u.warning()))
                            .child(u.button("启用服务", move |s, _, _| {
                                s.toggle_service(key, service_index)
                            })),
                    )
                })
                .when(!v.is_null(), |r| {
                    r.child(u.small(if udp {
                        format!("{}　·　允许来源：{}", strv(&v["address"]), strv(&v["rule"]))
                    } else {
                        strv(&v["address"]).to_owned()
                    }))
                });
        }
        col()
            .gap_3()
            .child(form_row(if udp { "组播地址" } else { "服务器" }, form))
            .when(!udp, |r| {
                r.child(form_row(
                    "订阅主题",
                    col()
                        .gap_1()
                        .children(self.error_at("/d/rule"))
                        .child(self.input("/d/rule").flex_none()),
                ))
            })
    }
    fn fields(&self, d: &Value) -> Div {
        let u = &self.ui;
        let fields = arr(&d["fields"]);
        let open = !self.expanded.contains("fields-hidden");
        let mut root = col().gap_2().pt_5().child(
            row()
                .child(
                    u.click(
                        row()
                            .flex_1()
                            .child(u.arrow(open))
                            .child(section_title("输入参数"))
                            .when(!open, |r| r.child(u.small(fields.len().to_string()))),
                        |s, _, _| {
                            s.toggle("fields-hidden".into());
                            Ok(())
                        },
                    )
                    .rounded_md()
                    .hover(|r| r.bg(u.hover())),
                )
                .child(
                    u.tool("plus", "添加字段", |s, w, cx| {
                        let fields = s.data["d"]["fields"].as_array_mut().unwrap();
                        let index = fields.len();
                        if index >= 64 {
                            return Err("最多 64 个字段".into());
                        }
                        fields.push(json!(["", "", true, "string", ""]));
                        s.expanded.remove("fields-hidden");
                        s.bind_fields(w, cx);
                        s.inputs[&format!("/d/fields/{index}/0")]
                            .update(cx, |i, cx| i.focus(w, cx));
                        w.on_next_frame(|w, cx| {
                            w.dispatch_action(Box::new(keyboard::RevealFocus), cx)
                        });
                        Ok(())
                    })
                    .bg(u.group()),
                ),
        );
        if !open || fields.is_empty() {
            return root;
        }
        let defaults = fields.iter().any(|f| f[2] != true);
        root = root.child(
            row()
                .gap_2()
                .child(grow().child(u.small("字段名")))
                .child(u.small("类型").w(px(86.)))
                .child(grow().child(u.small("示例值")))
                .when(defaults, |r| r.child(grow().child(u.small("默认值"))))
                .child(div().w(px(102.))),
        );
        for (i, f) in fields.iter().enumerate() {
            let field = |n: usize| self.input(&format!("/d/fields/{i}/{n}"));
            let required = f[2] == true;
            let mut block = col().gap_2();
            for n in [0, 1, 4] {
                block = block.children(self.error_at(&format!("/d/fields/{i}/{n}")));
            }
            let top = row()
                .gap_2()
                .child(field(0))
                .child(
                    u.select(
                        strv(&f[3]),
                        opts(&[
                            ("string", "文本"),
                            ("number", "数字"),
                            ("boolean", "布尔值"),
                        ]),
                        move |s, k, _, _| {
                            s.data["d"]["fields"][i][3] = json!(k);
                            Ok(())
                        },
                    )
                    .w(px(86.)),
                )
                .child(field(1))
                .when(defaults, |r| {
                    r.child(if required { grow() } else { field(4) })
                })
                .child(
                    u.click(
                        row()
                            .gap_1()
                            .w(px(58.))
                            .child(
                                row()
                                    .size(px(15.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(u.line())
                                    .justify_center()
                                    .when(required, |r| {
                                        r.bg(u.selected())
                                            .text_color(white())
                                            .child(icon("check", 13.))
                                    }),
                            )
                            .child("必填"),
                        move |s, _, _| {
                            s.data["d"]["fields"][i][2] = json!(!required);
                            if !required
                                && s.drafts
                                    .error
                                    .as_ref()
                                    .is_some_and(|(key, _, _)| key == &format!("/d/fields/{i}/4"))
                            {
                                s.drafts.error = None;
                            }
                            Ok(())
                        },
                    )
                    .rounded_md()
                    .hover(|r| r.bg(u.hover())),
                )
                .child(u.tool("trash", "删除字段", move |s, w, cx| {
                    s.data["d"]["fields"].as_array_mut().unwrap().remove(i);
                    s.bind_fields(w, cx);
                    Ok(())
                }));
            root = root.child(block.child(top));
        }
        root
    }
    fn body_form(&self) -> Div {
        let d = &self.data["d"];
        let u = &self.ui;
        let mut chips = row().gap_1().flex_wrap();
        let fields = arr(&d["fields"])
            .iter()
            .filter(|f| !strv(&f[0]).is_empty())
            .collect::<Vec<_>>();
        let all = self.expanded.contains("all-variables");
        for f in fields.iter().take(if all { fields.len() } else { 6 }) {
            let tag = format!("{{{}}}", strv(&f[0]));
            chips = chips.child(
                u.button(tag.clone(), move |s, w, cx| {
                    let text = s.inputs["/d/body"].update(cx, |i, cx| {
                        i.focus(w, cx);
                        i.replace(tag.clone(), w, cx);
                        i.value().to_string()
                    });
                    s.data["d"]["body"] = json!(text);
                    Ok(())
                })
                .bg(u.group())
                .max_w(px(250.))
                .truncate()
                .h(px(28.)),
            );
        }
        col()
            .gap_2()
            .child(section_title("通知内容"))
            .children(self.error_at("/d/body"))
            .child(self.input("/d/body").flex_none())
            .when(!fields.is_empty(), |r| {
                r.child(chips.when(fields.len() > 6, |r| {
                    r.child(
                        u.button(
                            if all { "收起变量" } else { "全部变量" },
                            |s, _, _| {
                                s.toggle("all-variables".into());
                                Ok(())
                            },
                        )
                        .h(px(28.)),
                    )
                }))
            })
    }
    fn choose(&mut self, n: usize, w: &mut Window, cx: &mut Cx) -> Done {
        let fx = self.data["d"]["fx"].as_array_mut().unwrap();
        if fx.contains(&json!(n)) {
            if fx.len() == 1 {
                return Err("至少保留一种通知效果".into());
            }
            fx.retain(|v| *v != n);
            self.expanded.remove(&format!("fx{n}"));
            if !self.expanded.iter().any(|k| k.starts_with("fx")) {
                self.expanded.insert(format!("fx{}", fx[0]));
            }
        } else {
            fx.push(json!(n));
            fx.sort_by_key(|v| v.as_u64());
            self.expanded.retain(|k| !k.starts_with("fx"));
            self.expanded.insert(format!("fx{n}"));
        }
        self.start = Instant::now();
        self.init_effects(w, cx)
    }
    pub(super) fn play_sample(&mut self, fx: Option<usize>) -> Done {
        self.audio.pending = None;
        let mut rule = self.data["d"].clone();
        if strv(&rule["name"]).trim().is_empty() {
            rule["name"] = json!("预览")
        }
        if let Some(n) = fx {
            rule["fx"] = json!([n])
        }
        if arr(&rule["fx"]).contains(&json!(5))
            && let Some(file) = strv(&rule["cfg"]["animation"]).strip_prefix("custom:")
            && !arr(&media(json!(["animation-files"]))?["custom"])
                .iter()
                .any(|v| v == file)
        {
            return Err("动画文件缺失，请重新导入".into());
        }
        panel::ask(json!(["sample", rule]))?;
        self.note("已提交预览");
        Ok(())
    }
    pub(super) fn editor(&self, i: Option<usize>) -> Div {
        let d = &self.data["d"];
        let u = &self.ui;
        let t = kind(d);
        let enabled = d["enabled"] == true;
        let fx = arr(&d["fx"]);
        let title = if self.data["copy"] == true {
            format!("复制 {}", SOURCE_TITLES[t])
        } else if i.is_some() {
            format!("编辑 {}", SOURCE_TITLES[t])
        } else {
            SOURCE_TITLES[t].to_owned()
        };
        let mut page = col()
            .child(
                self.mark(
                    "基本信息",
                    row()
                        .mb_4()
                        .child(u.symbol(t, 36.).rounded_full())
                        .child(h2(title))
                        .child("启用")
                        .child(u.switch(enabled, move |s, _, _| {
                            s.data["d"]["enabled"] = json!(!enabled);
                            Ok(())
                        })),
                ),
            )
            .child(form_row(
                "名称",
                col()
                    .gap_1()
                    .children(self.error_at("/d/name"))
                    .child(self.input("/d/name").flex_none()),
            ))
            .children(self.error_at("/d/source"))
            .child(self.source_form(d).mt_3())
            .when(t != 3, |r| r.child(self.mark("输入参数", self.fields(d))))
            .child(self.mark("通知内容", self.body_form().pt_5()))
            .child(self.mark("通知效果", section_title("通知效果").pt_5().mb_2()))
            .children(self.error_at("/d/effects"));
        for (group, labels) in EFFECTS.chunks(3).enumerate() {
            let mut line = row().gap_3().mb_2();
            for (index, &label) in labels.iter().enumerate() {
                let n = group * 3 + index;
                let on = fx.contains(&json!(n));
                let ink = if on { u.accent() } else { u.quiet() };
                line = line.child(
                    u.click(
                        row()
                            .flex_1()
                            .min_w_0()
                            .h(px(40.))
                            .px_3()
                            .gap_2()
                            .rounded_lg()
                            .bg(if on { u.tint() } else { u.group() })
                            .child(icon(format!("effect{n}"), 18.).text_color(ink))
                            .child(
                                grow()
                                    .text_color(if on { u.accent() } else { u.fg() })
                                    .child(label),
                            )
                            .child(
                                row()
                                    .size(px(16.))
                                    .rounded(px(5.))
                                    .border_1()
                                    .justify_center()
                                    .border_color(if on { u.selected() } else { u.quiet() })
                                    .when(on, |r| r.bg(u.selected()).child(icon("check", 13.))),
                            ),
                        move |s, w, cx| s.choose(n, w, cx),
                    )
                    .hover(|r| r.bg(u.hover())),
                );
            }
            page = page.child(line);
        }
        let msg = sample(d);
        for n in fx.iter().filter_map(Value::as_u64).map(|n| n as usize) {
            let key = format!("fx{n}");
            let open = self.expanded.contains(&key);
            let mut panel = col()
                .mt_2()
                .py_3()
                .border_t_1()
                .border_color(u.line())
                .child(
                    row()
                        .child(
                            u.click(
                                row()
                                    .flex_1()
                                    .min_w_0()
                                    .child(u.arrow(open))
                                    .child(bold(EFFECTS[n]))
                                    .when(!open, |r| {
                                        r.child(u.small(self.effect_info(n)).truncate().flex_1())
                                    }),
                                move |s, w, cx| {
                                    s.start = Instant::now();
                                    let was_open = s.expanded.contains(&key);
                                    let shifts =
                                        (0..n).any(|i| s.expanded.contains(&format!("fx{i}")));
                                    s.expanded.retain(|k| !k.starts_with("fx"));
                                    if !was_open {
                                        s.expanded.insert(key.clone());
                                        if shifts {
                                            s.jump(EFFECTS[n], w, cx);
                                        }
                                    }
                                    Ok(())
                                },
                            )
                            .id(("effect-header", n))
                            .rounded_md()
                            .hover(|r| r.bg(u.tint())),
                        )
                        .child(
                            u.button(if n == 4 { "试听" } else { "预览" }, move |s, _, _| {
                                s.play_sample(Some(n))
                            })
                            .bg(u.group()),
                        ),
                );
            if open {
                panel = panel.child(self.effect(n, &msg)).when(n == 5, |r| {
                    r.child(
                        u.click(
                            u.small("内置素材 · vinish.dev · CC BY 4.0")
                                .mt_3()
                                .text_color(u.accent()),
                            |_, _, _| media(json!(["animation-credits"])).map(|_| ()),
                        )
                        .hover(|r| r.underline()),
                    )
                });
            }
            page = page.child(self.mark(EFFECTS[n], panel));
        }
        page.when(!self.layout.split, |r| {
            r.child(self.effect_summary().mt_3())
        })
    }

    fn effect_info(&self, n: usize) -> String {
        let c = &self.data["d"]["cfg"];
        match n {
            0 => format!("{} 秒", c["seconds"]),
            1 => format!("{} 秒 · {} px", c["edgeTime"], c["width"]),
            2 => format!("{} 秒 · {} Hz", c["fillTime"], c["fillFrequency"]),
            3 => format!("{} 秒 · {} px", c["barrageTime"], c["size"]),
            4 => format!("音量 {}%", c["volume"]),
            _ => format!("大小 {}% · {} 次", c["animationSize"], c["animationRepeat"]),
        }
    }

    pub(super) fn effect_summary(&self) -> Div {
        let d = &self.data["d"];
        let msg = sample(d);
        let u = &self.ui;
        u.panel()
            .gap_2()
            .child(section_title("效果预览"))
            .when(!self.layout.split, |r| r.child(u.small(effects(d))))
            .child(bold(msg[0].clone()))
            .child(msg[1].clone())
            .when(arr(&d["fx"]).contains(&json!(3)), |r| {
                r.child(format!("弹幕：{}", msg[2]))
            })
            .when(self.layout.split, |mut r| {
                for n in arr(&d["fx"])
                    .iter()
                    .filter_map(Value::as_u64)
                    .map(|v| v as usize)
                {
                    r = r.child(
                        row()
                            .border_t_1()
                            .border_color(u.line())
                            .pt_2()
                            .child(EFFECTS[n])
                            .child(grow())
                            .child(u.small(self.effect_info(n))),
                    );
                }
                r
            })
    }
}
#[cfg(test)]
mod tests {
    use super::{check_content, draft, json, normalize, sample};
    #[test]
    fn locate_first_invalid_input_and_template() {
        let mut d = json!({"fields":[["x","ok",true],["x","abc",false,"number","wrong"]],"fx":[0,3],"body":"{missing}","cfg":{"title":"{bad}","line":"{bad}"}});
        let path = |v: &serde_json::Value| check_content(v).unwrap_err().0;
        assert_eq!(path(&d), "/d/fields/1/0");
        d["fields"][1][0] = json!("num");
        assert_eq!(path(&d), "/d/fields/1/4");
        d["fields"][1][4] = json!("42");
        assert_eq!(path(&d), "/d/fields/1/1");
        d["fields"][1][1] = json!("5");
        assert_eq!(path(&d), "/d/body");
        d["body"] = json!("{x}");
        assert_eq!(path(&d), "/d/cfg/title");
        d["cfg"]["title"] = json!("{num}");
        assert_eq!(path(&d), "/d/cfg/line");
        d["fx"] = json!([0]);
        check_content(&d).unwrap();
    }
    #[test]
    fn draft_compatibility() {
        let cfg = json!({"services":{"groups":[{"id":"home"}]}});
        for t in 0..4 {
            let mut d = draft(t, &cfg, None);
            d["name"] = json!("新规则");
            d["id"] = json!("test");
            normalize(&mut d, &cfg);
            assert!(!sample(&d)[1].is_empty());
            crate::hooks::validate(&json!([d])).unwrap();
            d["fx"] = json!([5]);
            crate::hooks::validate(&json!([d])).unwrap();
        }
    }
    #[test]
    fn animation_snap_defaults_on_and_preserves_explicit_off() {
        let mut d = json!({"fields":[], "cfg":{"animationPosition":"custom"}});
        normalize(&mut d, &json!({}));
        assert_eq!(d["cfg"]["animationSnap"], true);
        d["cfg"]["animationSnap"] = json!(false);
        normalize(&mut d, &json!({}));
        assert_eq!(d["cfg"]["animationSnap"], false);
    }
    #[test]
    fn legacy_speed_tone_and_defaults() {
        let mut d = json!({"fields":[["key","",false,"string","替代"]],"cfg":{"speed":12,"tone":880,"edgeTime":4},"body":"{key}"});
        normalize(&mut d, &json!({}));
        assert_eq!(d["cfg"]["scrollSpeed"], 50);
        assert_eq!(d["cfg"]["barrageTime"], 12);
        assert_eq!(d["cfg"]["edgeSpeed"], 50);
        assert_eq!(d["cfg"]["tone"], "system:Ping.aiff");
        assert_eq!(sample(&d)[1], "替代");
    }
}
