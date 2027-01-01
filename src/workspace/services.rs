use super::*;
const GROUP: &str = "groups";
const REMOTE: &str = "remotes";
fn source(key: &str) -> usize {
    match key {
        "http" => 0,
        GROUP => 1,
        _ => 2,
    }
}
fn remote_address(raw: &str) -> String {
    let Some((scheme, host)) = raw.split_once("://") else {
        return raw.into();
    };
    if host.contains(':') {
        raw.into()
    } else {
        format!("{raw}:{}", if scheme == "mqtts" { 8883 } else { 1883 })
    }
}
use snotice_core::agent::AgentId;
impl Settings {
    fn service_users(&self, key: &str, id: &str) -> Vec<&str> {
        arr(&self.cfg["hooks"])
            .iter()
            .filter(|d| {
                kind(d) == source(key)
                    && match key {
                        GROUP => d["groupId"] == id,
                        REMOTE => d["builtin"] != true && d["remoteId"] == id,
                        "broker" => d["builtin"] == true,
                        _ => true,
                    }
            })
            .map(|d| strv(&d["name"]))
            .collect()
    }
    pub(super) fn toggle_service(&mut self, key: &str, i: Option<usize>) -> Done {
        if key == "http" {
            return self.save("httpOn", json!(self.cfg["httpOn"] != true));
        }
        let mut v = self.cfg["services"].clone();
        let on = if let Some(i) = i {
            &mut v[key][i]["enabled"]
        } else {
            &mut v["broker"]["on"]
        };
        *on = json!(*on != true);
        self.save("services", v)
    }
    pub(super) fn services(&self) -> Div {
        let u = &self.ui;
        let mut page = col()
            .child(h2("服务设置"))
            .child(h3("HTTP 服务"))
            .child(self.service_row("http", None))
            .child(h3("AI Agent · 通知接入"));
        for agent in AgentId::ALL {
            page = page.child(self.agent_row(agent));
        }
        page = page.child(h3("Codex 通知策略"));
        for (key, label) in [
            ("codexGroup", "聚合 2 秒内的重复通知"),
            ("codexQuiet", "Codex 或来源终端在前台时免打扰（授权除外）"),
            ("codexJump", "点击系统通知切回 Codex"),
        ] {
            if key == "codexGroup" || crate::platform::desktop().codex_integration() {
                let on = self.cfg[key] == true;
                page = page.child(
                    row()
                        .min_h(px(36.))
                        .child(grow().child(label))
                        .child(u.switch(on, move |s, _, _| s.save(key, json!(!on)))),
                );
            }
        }
        if crate::platform::desktop().terminal_jump() {
            let on = self.cfg["terminalJump"] == true;
            let precise = self.cfg["terminalPreciseJump"] == true;
            page = page.child(h3("终端返回")).child(
                row()
                    .min_h(px(36.))
                    .child(grow().child("点击 OpenCode 和 DeepSeek Harness 通知返回来源终端"))
                    .child(u.switch(on, move |s, _, _| s.save("terminalJump", json!(!on)))),
            );
            if on {
                page = page.child(
                    row()
                        .min_h(px(36.))
                        .child(grow().child("精确定位标签页或分屏"))
                        .child(u.switch(precise, move |s, _, _| {
                            if precise {
                                return s.save("terminalPreciseJump", json!(false));
                            }
                            s.check(
                                "开启",
                                "点击通知时将尝试选择来源标签页或分屏，可能需要 macOS 自动化权限。",
                                |s, _, _| s.save("terminalPreciseJump", json!(true)),
                            );
                            Ok(())
                        })),
                );
            }
        }
        for (key, title, hint) in [
            (GROUP, "局域网组播", "添加组播地址"),
            (REMOTE, "MQTT 服务", "添加外部服务器"),
        ] {
            page = page.child(
                row()
                    .mt(px(18.))
                    .mb_1()
                    .child(grow().child(section_title(title)))
                    .child(
                        u.tool("plus", hint, move |s, w, cx| {
                            s.open_service(key, None, w, cx)
                        })
                        .text_color(u.accent()),
                    ),
            );
            let list = arr(&self.cfg["services"][key]);
            if key == REMOTE {
                page = page.child(self.service_row("broker", None))
            } else if list.is_empty() {
                page = page.child(u.small("暂无组播地址").my_2())
            }
            for i in 0..list.len() {
                page = page.child(self.service_row(key, Some(i)))
            }
        }
        page
    }
    fn update_agent(&mut self, agent: AgentId, action: &str) -> Done {
        let reply = panel::ask(json!(["agent", agent.key(), action]))?;
        prefs::sync_child(reply["config"].clone());
        self.cfg = prefs::current();
        self.agents[agent.key()] = json!({"status":reply["status"],"path":reply["path"]});
        self.note(if action == "remove" {
            "已卸载接入文件中的托管内容，保留通知触发器"
        } else {
            match agent {
                AgentId::Codex => "已写入 hooks.json，请在 Codex /hooks 中审核并信任",
                AgentId::OpenCode => "已写入插件，请重新加载 OpenCode 服务",
                AgentId::DeepSeekHarness => "已生成配置，请在宿主挂载 dsh-hooks-codex",
            }
        });
        Ok(())
    }
    fn agent_row(&self, agent: AgentId) -> Div {
        let info = &self.agents[agent.key()];
        let u = &self.ui;
        let installed = info["status"] == "installed";
        let partial = info["status"] == "partial";
        let error = info["error"].as_str().map(|e| format!("配置异常 · {e}"));
        let conflict = info["status"] == "conflict";
        let status = if conflict {
            "存在冲突 · 请检查已修改的接入文件"
        } else if let Some(reason) = error.as_deref() {
            reason
        } else if installed || partial {
            if self.cfg["httpOn"] != true {
                "HTTP 服务已关闭"
            } else if partial {
                "需要修复 · 请检查程序路径和触发器"
            } else {
                match agent {
                    AgentId::Codex => "已配置 · 请在 Codex /hooks 中确认信任",
                    AgentId::OpenCode => "已配置 · 请重新加载 OpenCode",
                    AgentId::DeepSeekHarness => "已配置 · 需手动挂载 dsh-hooks-codex",
                }
            }
        } else if agent == AgentId::DeepSeekHarness {
            "未接入 · 仅本轮结束，需手动挂载"
        } else {
            "未接入 · 本轮结束、等待授权"
        };
        let header = row()
            .min_h(px(66.))
            .gap_2()
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(bold(match agent {
                        AgentId::Codex => "Codex Hooks",
                        AgentId::OpenCode => "OpenCode · 实验性",
                        AgentId::DeepSeekHarness => "DeepSeek Harness · 实验性配置接入",
                    }))
                    .child(u.small(status.to_owned())),
            )
            .when(agent == AgentId::DeepSeekHarness && installed, |r| {
                let snippet = format!(include_str!("../agent/deepseek.patch.yml"), info["path"]);
                r.child(u.tool("copy", "复制挂载配置", super::pages::copy(snippet)))
            })
            .when(conflict, |r| {
                r.child(u.tool(
                    "copy",
                    "复制冲突文件路径",
                    super::pages::copy(strv(&info["path"]).to_owned()),
                ))
            })
            .when(conflict || error.is_some(), |r| {
                r.child(u.button("重试", |s, _, _| {
                    s.reload();
                    Ok(())
                }))
            })
            .when(installed || partial, |r| {
                r.child(u.button("卸载", move |s, _, _| {
                    s.check(
                        "卸载",
                        "仅移除此来源的 SNotice 托管内容，保留其他命令和通知触发器。",
                        move |s, _, _| s.update_agent(agent, "remove"),
                    );
                    Ok(())
                }))
            })
            .when(!installed && !conflict && error.is_none(), |r| {
                r.child(u.primary(
                    if partial {
                        "修复"
                    } else if agent == AgentId::DeepSeekHarness {
                        "生成配置"
                    } else {
                        "一键接入"
                    },
                    move |s, _, _| {
                        if !partial {
                            return s.update_agent(agent, "install");
                        }
                        s.check(
                            "修复",
                            "仅更新 SNotice 托管配置并补齐缺失的通知触发器。",
                            move |s, _, _| s.update_agent(agent, "install"),
                        );
                        Ok(())
                    },
                ))
            });
        let mut section = col().child(header);
        for (i, rule) in arr(&self.cfg["hooks"]).iter().enumerate() {
            if kind(rule) == 0
                && let Some(event) = agent.managed_kind(strv(&rule["id"]))
            {
                let label = event.text().1;
                section = section.child(
                    row()
                        .min_h(px(30.))
                        .pl_3()
                        .child(
                            grow()
                                .child(u.small(strv(&rule["name"]).to_owned()))
                                .overflow_hidden(),
                        )
                        .child(u.tool(
                            "edit",
                            format!("编辑{label}触发器"),
                            move |s, w, cx| s.edit(Some(i), 0, None, false, w, cx),
                        )),
                );
            }
        }
        section
    }
    fn service_row(&self, key: &'static str, i: Option<usize>) -> Div {
        let u = &self.ui;
        let b = &self.cfg["services"]["broker"];
        let v = &self.cfg["services"][key][i.unwrap_or_default()];
        let (id, name, address, on) = match key {
            "http" => (
                "http",
                "本机 HTTP 服务器".into(),
                strv(&self.cfg["bind"]).to_owned(),
                self.cfg["httpOn"] == true,
            ),
            "broker" => (
                "builtin",
                "内置服务器".into(),
                format!(
                    "{}:{}",
                    if b["lan"] == true {
                        "0.0.0.0"
                    } else {
                        "127.0.0.1"
                    },
                    b["port"]
                ),
                b["on"] == true,
            ),
            _ => (
                strv(&v["id"]),
                format!(
                    "{}{}",
                    if key == REMOTE { "外部 · " } else { "" },
                    strv(&v["name"])
                ),
                strv(&v["address"]).to_owned(),
                v["enabled"] == true,
            ),
        };
        let users = self.service_users(key, id);
        let open = self.expanded.contains(id);
        let card_id = SharedString::from(format!("service-{key}-{id}"));
        let id = id.to_owned();
        let status = if !on {
            "已关闭"
        } else if key == "http" {
            "运行中"
        } else {
            self.runtime[&id].as_str().unwrap_or(if key == REMOTE {
                "等待触发器"
            } else {
                "等待服务"
            })
        };
        let header = row()
            .h(px(66.))
            .gap(px(if self.layout.compact { 8. } else { 16. }))
            .child(
                u.click(
                    row()
                        .flex_1()
                        .min_w_0()
                        .child(u.arrow(open))
                        .when(!self.layout.compact, |r| {
                            r.child(u.symbol(source(key), 36.))
                        })
                        .child(
                            col().flex_1().child(bold(name).truncate()).child(
                                u.small(address.clone())
                                    .font_family(crate::platform::MONOSPACE)
                                    .truncate(),
                            ),
                        )
                        .child(
                            col()
                                .items_end()
                                .child(
                                    u.small(status.to_owned())
                                        .text_color(u.status_color(status))
                                        .max_w(px(155.))
                                        .truncate(),
                                )
                                .child(u.small(format!("{} 个触发器", users.len()))),
                        ),
                    move |s, _, _| {
                        s.toggle(id.clone());
                        Ok(())
                    },
                ),
            )
            .child(u.switch(on, move |s, _, _| s.toggle_service(key, i)))
            .child(u.tool("edit", "编辑", move |s, w, cx| {
                s.open_service(key, i, w, cx)
            }));
        let mut card = col().mx(-px(10.)).px(px(10.)).rounded_lg().child(header);
        if open {
            let info = |label: &'static str, text: String| {
                row()
                    .items_start()
                    .child(div().w(px(86.)).text_color(u.quiet()).child(label))
                    .child(grow().child(text))
            };
            let mut more = col()
                .gap_2()
                .pl(px(if self.layout.compact { 24. } else { 72. }))
                .pb_4()
                .text_size(px(13.))
                .child(info("服务地址", address));
            if key == "broker" {
                more = more
                    .child(info(
                        "监听范围",
                        if b["lan"] == true {
                            "局域网"
                        } else {
                            "仅本机"
                        }
                        .into(),
                    ))
                    .child(info(
                        "身份认证",
                        if b["auth"] == true {
                            "用户名和密码"
                        } else {
                            "无需认证"
                        }
                        .into(),
                    ))
                    .child(info(
                        "连接设备",
                        format!(
                            "{} 台",
                            self.runtime["clients"].as_u64().unwrap_or_default()
                        ),
                    ));
            } else if key != REMOTE {
                more = more.child(info(
                    "来源白名单",
                    strv(if key == GROUP {
                        &v["rule"]
                    } else {
                        &self.cfg["allow"]
                    })
                    .into(),
                ))
            }
            card = card.bg(u.group()).child(
                more.child(info("状态", status.into()))
                    .child(
                        row()
                            .items_start()
                            .child(div().w(px(86.)).text_color(u.quiet()).child("关联触发器"))
                            .child(
                                grow()
                                    .when(users.is_empty(), |r| r.child("暂无"))
                                    .when(!users.is_empty(), |r| {
                                        r.child(self.reference_links(&users))
                                    }),
                            ),
                    )
                    .child(
                        row().child(
                            u.button("＋ 新建触发器", move |s, w, cx| {
                                s.edit(None, source(key), i, false, w, cx)
                            })
                            .bg(u.bg()),
                        ),
                    ),
            );
        }
        let hover = u.group();
        div().child(card.id(card_id).hover(move |r| r.bg(hover)))
    }
    pub(super) fn open_service(
        &mut self,
        key: &'static str,
        i: Option<usize>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Done {
        let services = &self.cfg["services"];
        let (form, fields) = match key {
            "http" => (
                json!({"host":self.cfg["bind"],"allow":self.cfg["allow"]}),
                vec![("host", "127.0.0.1:38761"), ("allow", "127.0.0.1")],
            ),
            "broker" => {
                let b = &services["broker"];
                let mut f = b.clone();
                f["password"] = json!("");
                f["user"] = json!(strv(&b["user"]));
                (
                    f,
                    vec![
                        ("port", "1883"),
                        ("user", "用户名"),
                        (
                            "password",
                            if b["password"].is_null() {
                                "至少 8 字节"
                            } else {
                                "留空保留原密码"
                            },
                        ),
                    ],
                )
            }
            _ => {
                let v = i.map(|i| &services[key][i]).unwrap_or(&Value::Null);
                (
                    json!({"name":strv(&v["name"]),"address":strv(&v["address"]),"rule":strv(&v["rule"])}),
                    vec![
                        (
                            "name",
                            if key == GROUP {
                                "例如：客厅设备"
                            } else {
                                "例如：办公室"
                            },
                        ),
                        (
                            "address",
                            if key == GROUP {
                                "239.255.86.42:8643"
                            } else {
                                "mqtt://broker.local:1883"
                            },
                        ),
                        ("rule", "192.168.1.0/24"),
                    ],
                )
            }
        };
        self.drafts.service = Some(form.clone());
        self.drafts.error = None;
        self.data["form"] = form;
        self.modal = Some(Modal::Service(key, i));
        for (field, hint) in fields {
            self.bind(&format!("/form/{field}"), hint, w, cx)
        }
        Ok(())
    }
    pub(super) fn service_form(&self, key: &'static str, i: Option<usize>) -> (Div, Div) {
        let f = &self.data["form"];
        let u = &self.ui;
        let mut form = col().gap_1();
        let mut buttons = row().justify_end().flex_none().px_6().pb_5().pt_2();
        match key {
            "http" => {
                form = form
                    .child(h2("HTTP 设置"))
                    .child(self.labeled("监听地址与端口", "/form/host"))
                    .child(self.labeled("允许访问的 IP / CIDR", "/form/allow"))
            }
            "broker" => {
                let lan = f["lan"] == true;
                let auth = f["auth"] == true;
                form = form
                    .child(h2("内置 MQTT 服务器"))
                    .child(div().mt_3().child("监听范围"))
                    .child(u.select(
                        if lan { "lan" } else { "local" },
                        opts(&[("local", "仅本机 · 127.0.0.1"), ("lan", "局域网 · 0.0.0.0")]),
                        |s, k, _, _| {
                            s.data["form"]["lan"] = json!(k == "lan");
                            if k == "lan" {
                                s.data["form"]["auth"] = json!(true)
                            }
                            Ok(())
                        },
                    ))
                    .child(self.labeled("监听端口", "/form/port"))
                    .child(
                        row()
                            .my_2()
                            .justify_between()
                            .child("用户名和密码认证")
                            .child(if lan {
                                u.switch_track(auth).id(u.id()).opacity(0.6)
                            } else {
                                u.switch(auth, move |s, _, _| {
                                    s.data["form"]["auth"] = json!(!auth);
                                    Ok(())
                                })
                            }),
                    )
                    .when(lan, |r| {
                        r.child(u.small("局域网模式需要认证，MQTT 连接未加密。"))
                    })
                    .when(auth, |r| {
                        r.child(self.labeled("用户名", "/form/user"))
                            .child(self.labeled("密码", "/form/password"))
                    });
            }
            _ => {
                let udp = key == GROUP;
                form = form
                    .child(h2(format!(
                        "{}{}",
                        if i.is_some() { "编辑" } else { "添加" },
                        if udp {
                            "组播地址"
                        } else {
                            "外部 MQTT 服务器"
                        }
                    )))
                    .child(self.labeled(if udp { "名称" } else { "服务器名称" }, "/form/name"))
                    .child(self.labeled(
                        if udp {
                            "组播地址与端口"
                        } else {
                            "Broker 地址"
                        },
                        "/form/address",
                    ))
                    .when(udp, |r| {
                        r.child(self.labeled("来源白名单（IPv4 或 CIDR，逗号分隔）", "/form/rule"))
                    })
                    .when(!udp, |r| r.child(u.small("地址支持 mqtt:// 或 mqtts://")));
                if let Some(i) = i {
                    let refs = self
                        .service_users(key, strv(&self.cfg["services"][key][i]["id"]))
                        .len();
                    if refs > 0 {
                        form = form.child(u.small(format!(
                            "修改将同步应用到 {refs} 个触发器。删除前请先切换这些触发器的服务。"
                        )))
                    } else {
                        buttons = buttons
                            .child(
                                u.button("删除", move |s, _, _| {
                                    s.check(
                                        "删除服务",
                                        format!("删除「{}」？", strv(&s.data["form"]["name"])),
                                        move |s, _, _| {
                                            let mut v = s.cfg["services"].clone();
                                            v[key].as_array_mut().unwrap().remove(i);
                                            s.save("services", v)?;
                                            s.close_modal();
                                            Ok(())
                                        },
                                    );
                                    Ok(())
                                })
                                .text_color(u.danger()),
                            )
                            .child(grow())
                    }
                }
            }
        }
        if matches!(key, "http" | "broker") {
            let count = self.service_users(key, "").len();
            buttons = buttons.child(grow().child(u.small(format!("影响 {count} 个触发器"))));
        }
        (
            form,
            buttons
                .child(u.button("取消", |s, w, cx| {
                    s.leave(Leave::Dismiss, w, cx);
                    Ok(())
                }))
                .child(u.primary("保存", move |s, w, cx| s.submit_service(key, i, w, cx))),
        )
    }
    pub(super) fn submit_service(
        &mut self,
        key: &str,
        i: Option<usize>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Done {
        let mut path = "/form/address";
        match self.commit_service(key, i, &mut path) {
            Ok(()) => Ok(()),
            Err(e) => self.invalid(path, e, w, cx),
        }
    }
    fn commit_service(&mut self, key: &str, i: Option<usize>, path: &mut &'static str) -> Done {
        let f = &self.data["form"];
        let mut v = self.cfg["services"].clone();
        if key == "http" {
            *path = "/form/host";
            let host = strv(&f["host"]).trim();
            let rules = strv(&f["allow"]).trim();
            let addr = host
                .parse::<std::net::SocketAddrV4>()
                .map_err(|_| "请填写 IPv4 地址和端口，例如 127.0.0.1:38761")?;
            if addr.port() == 0 || v["broker"]["port"] == addr.port() {
                return Err("HTTP 端口无效或已分配给 MQTT 服务".into());
            }
            *path = "/form/allow";
            crate::server::rules(rules)
                .map_err(|_| "请填写有效的 IP 或 CIDR，多个地址用逗号分隔")?;
            *path = "/form/host";
            self.cfg = prefs::update_network(host, rules)?;
        } else if key == "broker" {
            *path = "/form/port";
            let mut b = f.clone();
            let port = b["port"]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .or_else(|| strv(&b["port"]).trim().parse().ok())
                .filter(|p| *p > 0)
                .ok_or("端口范围为 1 到 65535")?;
            if strv(&self.cfg["bind"]).rsplit(':').next() == Some(&port.to_string()) {
                return Err("该端口已分配给 HTTP 服务".into());
            }
            b["port"] = json!(port);
            if b["auth"] == true {
                b["user"] = json!(strv(&b["user"]).trim());
                if b["password"] == "" {
                    b["password"] = v[key]["password"].clone()
                }
                if !(1..=128).contains(&strv(&b["user"]).len()) {
                    *path = "/form/user";
                    return Err("请填写用户名（最多 128 字节）".into());
                }
                if !(8..=256).contains(&strv(&b["password"]).len()) {
                    *path = "/form/password";
                    return Err("密码长度应为 8 至 256 字节".into());
                }
            } else {
                for k in ["user", "password"] {
                    b.as_object_mut().unwrap().remove(k);
                }
            }
            v[key] = b;
            self.save("services", v)?;
        } else {
            let name = strv(&f["name"]).trim();
            let addr = strv(&f["address"]).trim();
            let list = v[key].as_array_mut().ok_or("缺少服务列表")?;
            if name.is_empty()
                || list
                    .iter()
                    .enumerate()
                    .any(|(j, v)| Some(j) != i && v["name"] == name)
            {
                *path = "/form/name";
                return Err("请输入不重复的名称".into());
            }
            let mut item = i
                .map(|i| list[i].clone())
                .unwrap_or_else(|| json!({"id":uid(),"enabled":true}));
            item["name"] = json!(name);
            if key == GROUP {
                crate::triggers::group_address(addr)?;
                item["address"] = json!(addr);
                item["rule"] = json!(
                    strv(&f["rule"])
                        .split(',')
                        .map(str::trim)
                        .collect::<Vec<_>>()
                        .join(",")
                );
            } else {
                item["address"] = json!(remote_address(addr));
                crate::triggers::broker(strv(&item["address"]))?;
            }
            if key == GROUP {
                *path = "/form/rule";
                crate::triggers::validate_group(addr, strv(&item["rule"]))?;
                *path = "/form/address";
            }
            let id = item["id"].clone();
            if let Some(i) = i {
                list[i] = item
            } else {
                list.push(item)
            }
            self.save("services", v)?;
            if matches!(self.page, Page::Edit(_)) {
                self.data["d"][if key == GROUP { "groupId" } else { "remoteId" }] = id
            }
        }
        self.close_modal();
        self.note("设置已保存");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::remote_address;
    #[test]
    fn mqtt_default_ports_respect_transport() {
        assert_eq!(remote_address("mqtt://device"), "mqtt://device:1883");
        assert_eq!(remote_address("mqtts://device"), "mqtts://device:8883");
        assert_eq!(remote_address("mqtts://device:1234"), "mqtts://device:1234");
    }
}
