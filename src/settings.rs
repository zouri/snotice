use super::*;
use serde_json::{Value, json};
pub struct Settings {
    pub logs: bool,
    page: usize,
    errors: bool,
    message: String,
}
impl Settings {
    pub fn new(logs: bool) -> Self {
        Self {
            logs,
            page: 0,
            errors: false,
            message: String::new(),
        }
    }
    fn button(
        label: String,
        active: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self) + 'static,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(label.clone()))
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .bg(rgb(if active { 0x146957 } else { 0xe4eeea }))
            .text_color(rgb(if active { 0xffffff } else { 0x213834 }))
            .hover(|s| s.bg(rgb(if active { 0x105046 } else { 0xd2e4de })))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.message.clear();
                action(this);
                cx.notify()
            }))
    }
    fn save(&mut self, k: &str, v: Value) {
        if let Err(e) = prefs::set(k, v) {
            self.message = format!("保存失败：{e}");
        }
    }
}
fn row(title: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(caption(title, 15, 0x25403a, 88))
}
impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = prefs::current();
        let mut root = div()
            .size_full()
            .bg(rgb(0xf8faf9))
            .text_color(rgb(0x172d2a))
            .text_size(px(14.))
            .line_height(px(22.))
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .child(format!("SNotice   :{}", c["port"])),
                    )
                    .child(Self::button("通知设置".into(), !self.logs, cx, |s| {
                        s.logs = false
                    }))
                    .child(Self::button("请求日志".into(), self.logs, cx, |s| {
                        panel::refresh(false);
                        s.logs = true;
                        s.page = 0;
                    })),
            );
        if self.logs {
            let log = prefs::LOG.lock().unwrap();
            let rows = log.iter().filter(|(code, _)| !self.errors || *code >= 400);
            let count = rows.clone().count();
            let last = count.saturating_sub(1) / 8;
            self.page = self.page.min(last);
            root = root.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(Self::button("仅错误".into(), self.errors, cx, |s| {
                        s.errors = !s.errors;
                        s.page = 0
                    }))
                    .child(Self::button("刷新".into(), false, cx, |s| {
                        panel::refresh(false);
                        s.page = 0
                    }))
                    .child(Self::button("清空".into(), false, cx, |_| {
                        panel::refresh(true)
                    }))
                    .child(div().flex_1().child(format!(
                        "共 {count} 条    {}/{}",
                        self.page + 1,
                        last + 1
                    )))
                    .child(Self::button("上一页".into(), false, cx, |s| {
                        s.page = s.page.saturating_sub(1)
                    }))
                    .child(Self::button("下一页".into(), false, cx, |s| s.page += 1)),
            );
            for (code, line) in rows.skip(self.page * 8).take(8) {
                root = root.child(
                    div()
                        .flex()
                        .gap_3()
                        .child(caption(
                            &code.to_string(),
                            14,
                            if *code >= 400 { 0xab342c } else { 0x146957 },
                            38,
                        ))
                        .child(div().truncate().child(line.clone())),
                );
            }
            return root;
        }
        for (title, key, values, labels) in [
            (
                "边缘特效",
                "defaultEdgeStyle",
                &prefs::STYLES[..],
                &["流光", "呼吸", "双轨", "虚线", "四角", "彩虹"][..],
            ),
            (
                "显示位置",
                "display",
                &prefs::DISPLAYS[..],
                &["主屏幕", "鼠标所在屏幕", "所有屏幕"][..],
            ),
            (
                "预览时长",
                "previewSeconds",
                &["2", "4", "8"][..],
                &["2 秒", "4 秒", "8 秒"][..],
            ),
        ] {
            let mut line = row(title);
            for (val, label) in values.iter().zip(labels) {
                let value = if key == "previewSeconds" {
                    json!(val.parse::<u32>().unwrap())
                } else {
                    json!(val)
                };
                line = line.child(Self::button(
                    label.to_string(),
                    c[key] == value,
                    cx,
                    move |s| s.save(key, value.clone()),
                ));
            }
            root = root.child(line);
        }
        let mut switches = row("通知通道");
        for (k, label) in [
            ("showFlash", "闪屏"),
            ("showBarrage", "弹幕"),
            ("showSound", "声音"),
        ] {
            let on = c[k] == true;
            let env = format!("SNOTICE_{}", k[4..].to_uppercase());
            switches = switches.child(Self::button(
                format!("{label} · {}", if on { "开" } else { "关" }),
                on,
                cx,
                move |s| {
                    if std::env::var_os(&env).is_some() {
                        s.message = format!("由环境变量 {env} 控制")
                    } else {
                        s.save(k, json!(!on))
                    }
                },
            ));
        }
        let state = unsafe { prefs::login_item(-1) };
        prefs::login_status(state);
        root.child(switches)
            .child(
                row("登录时启动").child(Self::button(
                    match state {
                        1 => "已开启",
                        2 => "待系统批准 · 取消",
                        0 => "已关闭",
                        3 => "尚未注册 · 尝试开启",
                        _ => "不可用",
                    }
                    .into(),
                    state == 1,
                    cx,
                    move |s| {
                        if state >= 0 {
                            let result =
                                unsafe { prefs::login_item(i32::from(matches!(state, 0 | 3))) };
                            if result < 0 || result == 3 {
                                s.message =
                                    "请将应用移至“应用程序”后重试，并检查系统登录项权限".into();
                            }
                        }
                    },
                )),
            )
            .child(
                row("本机预览")
                    .child(Self::button("播放边缘特效".into(), false, cx, |_| {
                        command(2)
                    }))
                    .child(Self::button("播放弹幕".into(), false, cx, |_| {
                        command(3)
                    })),
            )
            .child(
                div()
                    .truncate()
                    .text_color(rgb(0xab342c))
                    .child(self.message.clone()),
            )
    }
}
