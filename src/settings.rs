use super::*;
use serde_json::{Value, json};

const BLUE: u32 = 0x2064df;
#[derive(Clone, Copy)]
struct Theme(bool);
impl Theme {
    fn pick(self, light: u32, dark: u32) -> u32 {
        if self.0 { dark } else { light }
    }
    fn surface(self) -> u32 {
        self.pick(0xffffff, 0x242426)
    }
    fn muted(self) -> u32 {
        self.pick(0x627086, 0xb5b5be)
    }
    fn line(self) -> u32 {
        self.pick(0xe5e9f0, 0x404044)
    }
    fn danger(self) -> u32 {
        self.pick(0xb83241, 0xff9096)
    }
}

unsafe extern "C" {
    fn panel_appearance(mode: i32);
}
pub(crate) fn appearance() -> &'static str {
    let mode = match prefs::current()["appearance"].as_str() {
        Some("light") => 1,
        Some("dark") => 2,
        _ => 0,
    };
    // Only the settings child owns the AppKit appearance override.
    unsafe { panel_appearance(mode) };
    ["system", "light", "dark"][mode as usize]
}

fn row() -> Div {
    div().flex().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
}
fn heading(label: &'static str) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(label)
}
fn setting(t: Theme, label: &'static str) -> Div {
    row()
        .h(px(54.))
        .border_b_1()
        .border_color(rgb(t.line()))
        .child(div().flex_1().child(label))
}
fn toggle(t: Theme, on: bool) -> Div {
    row()
        .w(px(34.))
        .h(px(20.))
        .px(px(2.))
        .rounded_full()
        .bg(rgb(if on { BLUE } else { t.pick(0xb8c1ce, 0x626269) }))
        .when(on, |d| d.justify_end())
        .child(div().size(px(16.)).rounded_full().bg(white()))
}

// Miniature screens use the same ordering as prefs::STYLES.
fn screen(index: usize) -> Div {
    let mut frame = div()
        .relative()
        .w(px(60.))
        .h(px(38.))
        .rounded_md()
        .bg(rgb(0x16223b));
    let colors = [0x62deff, 0x8d99ff, 0xcc88ff, 0xff8396, 0xffcb67, 0x65efbf];
    for side in 0..4 {
        let horizontal = side % 2 == 0;
        let length = if horizontal { 50. } else { 28. };
        let count = match index {
            3 => {
                if horizontal {
                    7
                } else {
                    4
                }
            }
            4 => 2,
            5 => 6,
            _ => 1,
        };
        for i in 0..count {
            let step = length / count as f32;
            let span = match index {
                3 => step - 2.,
                4 => 9.,
                _ => step,
            };
            let offset = if index == 4 && i == 1 {
                length - span
            } else {
                i as f32 * step
            };
            let color = match index {
                0 if side > 0 => 0x345178,
                1 => 0xac9cff,
                5 => colors[if side < 2 { i } else { 5 - i }],
                _ => colors[0],
            };
            let bar = div().absolute().rounded_full().bg(rgb(color));
            frame = frame.child(if horizontal {
                bar.left(px(5. + offset))
                    .top(px(if side == 0 { 4. } else { 32. }))
                    .w(px(span))
                    .h(px(2.))
            } else {
                bar.top(px(5. + offset))
                    .left(px(if side == 1 { 54. } else { 4. }))
                    .h(px(span))
                    .w(px(2.))
            });
        }
    }
    if matches!(index, 1 | 2) {
        frame = frame.child(
            div()
                .absolute()
                .left(px(8.))
                .top(px(8.))
                .w(px(44.))
                .h(px(22.))
                .rounded_sm()
                .border_1()
                .border_color(rgb(if index == 1 { 0x625995 } else { 0xa188ff })),
        );
    }
    frame
}

use std::ffi::{CStr, c_char};
type Apply = extern "C" fn(i32, *const c_char, *const c_char, *mut c_char);
unsafe extern "C" {
    fn edit_network(kind: i32, bind: *const c_char, rules: *const c_char, apply: Apply);
}
extern "C" fn apply_network(
    kind: i32,
    bind: *const c_char,
    rules: *const c_char,
    error: *mut c_char,
) {
    // Swift supplies two C strings and a zeroed 1024-byte error buffer.
    let (bind, rules) = unsafe {
        (
            CStr::from_ptr(bind).to_string_lossy(),
            CStr::from_ptr(rules).to_string_lossy(),
        )
    };
    let result = if kind == 0 {
        prefs::update_network(bind.trim(), rules.trim()).map(drop)
    } else {
        let key = if kind == 1 { "multicast" } else { "mqtt" };
        let mut v = prefs::current()[key].clone();
        v["address"] = json!(bind.trim());
        v["filter"] = json!(rules.trim());
        prefs::set(key, v)
    };
    match result {
        Ok(_) => command(7),
        Err(e) => {
            let message = if e.len() > 1023 {
                "配置无效，请检查输入"
            } else {
                &e
            };
            unsafe { std::ptr::copy_nonoverlapping(message.as_ptr(), error.cast(), message.len()) }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    General,
    Flash,
    Barrage,
    Sound,
    Triggers,
    Logs,
}
const PAGES: [(Section, &str, &str); 3] = [
    (Section::Triggers, "旧版通知接口", "ϟ"),
    (Section::Logs, "请求日志", "☷"),
    (Section::General, "通用设置", "⚙︎"),
];
const OPTIONS: [(Section, &str); 4] = [
    (Section::General, "通用设置"),
    (Section::Flash, "闪屏设置"),
    (Section::Barrage, "弹幕设置"),
    (Section::Sound, "声音设置"),
];

const LOG_COLUMNS: [(&str, f32); 6] = [
    ("状态", 58.),
    ("时间", 78.),
    ("触发", 65.),
    ("路径 / 主题", 171.),
    ("来源", 128.),
    ("耗时 (ms)", 74.),
];

pub struct Settings {
    mode: &'static str,
    section: Section,
    trigger: usize,
    status: Value,
    detail: Option<prefs::RequestLog>,
    confirm: bool,
    page: usize,
    errors: bool,
    message: String,
}
impl Settings {
    pub fn advanced(&mut self) {
        self.navigate(false);
        self.mode = appearance();
        self.section = Section::General;
    }
    pub fn new(logs: bool) -> Self {
        Self {
            mode: appearance(),
            trigger: usize::MAX,
            status: Value::Null,
            section: if logs {
                Section::Logs
            } else {
                Section::Triggers
            },
            detail: None,
            confirm: false,
            page: 0,
            errors: false,
            message: String::new(),
        }
    }

    pub fn navigate(&mut self, logs: bool) {
        self.section = if logs {
            Section::Logs
        } else {
            Section::Triggers
        };
        self.trigger = usize::MAX;
        self.detail = None;
        self.page = 0;
        self.confirm = false;
        self.message.clear();
    }
    fn control(
        t: Theme,
        id: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self) + 'static,
    ) -> Stateful<Div> {
        row()
            .id(id)
            .justify_center()
            .h(px(30.))
            .px_3()
            .rounded_md()
            .cursor_pointer()
            .bg(rgb(if active {
                BLUE
            } else {
                t.pick(0xf0f3f8, 0x38383d)
            }))
            .text_color(rgb(if active {
                0xffffff
            } else {
                t.pick(0x36465c, 0xeeeeef)
            }))
            .hover(move |d| {
                d.bg(rgb(if active {
                    0x1854bf
                } else {
                    t.pick(0xe2e9f3, 0x494950)
                }))
            })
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

    fn history(&mut self, t: Theme, cx: &mut Context<Self>) -> Div {
        if let Some(entry) = &self.detail {
            let status = axum::http::StatusCode::from_u16(entry.code).unwrap();
            let mut detail = column().gap_2().child(row().child(
                Self::control(t, "back", false, cx, |s| s.detail = None).child("‹  返回列表"),
            ));
            for (key, value) in [
                ("响应状态", status.to_string()),
                ("触发方式", entry.method.clone()),
                ("路径 / 主题", entry.path.clone()),
                ("请求时间", entry.time.clone()),
                ("来源", entry.peer.to_string()),
                ("处理耗时", format!("{:.2} ms", entry.elapsed_ms)),
            ] {
                detail = detail.child(
                    setting(t, key).child(
                        div()
                            .max_w(px(445.))
                            .truncate()
                            .font_family("Menlo")
                            .child(value),
                    ),
                );
            }
            return detail;
        }
        let log = prefs::LOG.lock().unwrap();
        let errors = log.iter().filter(|r| r.code >= 400).count();
        let rows = log.iter().filter(|r| !self.errors || r.code >= 400);
        let count = if self.errors { errors } else { log.len() };
        let last = count.saturating_sub(1) / 8;
        self.page = self.page.min(last);
        let mut bar = row().gap_2();
        for (label, total, errors) in [("全部", log.len(), false), ("仅错误", errors, true)] {
            bar = bar.child(
                Self::control(t, label, self.errors == errors, cx, move |s| {
                    s.errors = errors;
                    s.page = 0;
                    s.confirm = false;
                })
                .child(format!("{label}  {total}")),
            );
        }
        bar = bar.child(div().flex_1());
        if self.confirm {
            bar = bar
                .child("清空全部日志？")
                .child(Self::control(t, "cancel", false, cx, |s| s.confirm = false).child("取消"))
                .child(
                    Self::control(t, "delete", true, cx, |s| {
                        panel::refresh(true);
                        s.confirm = false;
                        s.page = 0;
                    })
                    .bg(rgb(0xc33742))
                    .hover(|d| d.bg(rgb(0xad2836)))
                    .child("确认清空"),
                );
        } else {
            bar = bar.child(
                Self::control(t, "refresh", false, cx, |s| {
                    panel::refresh(false);
                    s.page = 0;
                })
                .child("刷新"),
            );
            if !log.is_empty() {
                bar = bar.child(
                    Self::control(t, "clear", false, cx, |s| s.confirm = true)
                        .text_color(rgb(t.danger()))
                        .child("清空全部"),
                );
            }
        }
        let mut list = column().flex_1();
        if count == 0 {
            list = list
                .items_center()
                .justify_center()
                .text_color(rgb(t.muted()))
                .child(if self.errors {
                    "没有错误请求"
                } else {
                    "暂无请求记录"
                });
        }
        if count > 0 {
            let mut header = row()
                .h(px(34.))
                .px_2()
                .rounded_md()
                .bg(rgb(t.pick(0xf1f4f9, 0x303034)))
                .text_color(rgb(t.muted()))
                .text_size(px(12.));
            for (name, width) in LOG_COLUMNS {
                header = header.child(div().w(px(width)).child(name));
            }
            list = list.child(header);
        }
        for (i, entry) in rows.skip(self.page * 8).take(8).enumerate() {
            let detail = entry.clone();
            let error = entry.code >= 400;
            let mut line = row()
                .id(("request", i))
                .h(px(45.))
                .px_2()
                .cursor_pointer()
                .hover(move |d| d.bg(rgb(t.pick(0xf1f4f9, 0x353539))))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.detail = Some(detail.clone());
                    cx.notify()
                }))
                .border_b_1()
                .border_color(rgb(t.line()))
                .font_family("Menlo")
                .text_size(px(12.));
            let badge = div()
                .px_2()
                .rounded_md()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if error {
                    t.danger()
                } else {
                    t.pick(0x09745c, 0x70e2bd)
                }))
                .bg(rgb(if error {
                    t.pick(0xffeaec, 0x552a32)
                } else {
                    t.pick(0xe1f7ef, 0x174138)
                }))
                .child(entry.code.to_string());
            line = line.child(row().w(px(LOG_COLUMNS[0].1)).child(badge));
            for (idx, value) in [
                entry.time.clone(),
                entry.method.clone(),
                entry.path.clone(),
                entry
                    .peer
                    .parse::<std::net::SocketAddr>()
                    .map(|a| a.ip().to_string())
                    .unwrap_or_else(|_| entry.peer.clone()),
                format!("{:.2}", entry.elapsed_ms),
            ]
            .into_iter()
            .enumerate()
            {
                line = line.child(
                    div()
                        .w(px(LOG_COLUMNS[idx + 1].1))
                        .pr_2()
                        .truncate()
                        .when(idx == 1, |d| {
                            d.font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t.pick(0x245ab5, 0x87bcff)))
                        })
                        .when(idx == 0 || idx == 3, |d| d.text_color(rgb(t.muted())))
                        .child(value),
                );
            }
            list = list.child(
                line.child(
                    div()
                        .text_color(rgb(t.muted()))
                        .text_size(px(18.))
                        .child("›"),
                ),
            );
        }
        column().flex_1().gap_3().child(bar).child(list).child(
            row()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .text_color(rgb(t.muted()))
                        .child(format!("共 {count} 条")),
                )
                .when(self.page > 0, |d| {
                    d.child(
                        Self::control(t, "prev", false, cx, |s| s.page = s.page.saturating_sub(1))
                            .child("上一页"),
                    )
                })
                .child(format!("{} / {}", self.page + 1, last + 1))
                .when(self.page < last, |d| {
                    d.child(Self::control(t, "next", false, cx, |s| s.page += 1).child("下一页"))
                }),
        )
    }

    fn choices(
        t: Theme,
        c: &Value,
        cx: &mut Context<Self>,
        title: &'static str,
        key: &'static str,
        items: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> Div {
        let mut line = setting(t, title).gap_1();
        for (label, value) in items {
            line = line.child(
                Self::control(t, label, c[key] == value, cx, move |s| {
                    s.save(key, value.clone())
                })
                .child(label),
            );
        }
        line
    }
    fn switch(
        t: Theme,
        c: &Value,
        cx: &mut Context<Self>,
        label: &'static str,
        key: &'static str,
    ) -> Div {
        let on = c[key] == true;
        setting(t, label).child(
            Self::control(t, key, false, cx, move |s| {
                let env = format!("SNOTICE_{}", key[4..].to_uppercase());
                if key != "showNotifications" && std::env::var_os(&env).is_some() {
                    s.message = format!("由环境变量 {env} 控制");
                } else {
                    s.save(key, json!(!on))
                }
            })
            .bg(rgb(t.surface()))
            .px_1()
            .child(toggle(t, on)),
        )
    }
    fn colors(t: Theme, c: &Value, cx: &mut Context<Self>, key: &'static str) -> Div {
        let mut line = setting(t, "颜色").gap_2();
        for hex in [
            "#FF0000", "#FF854A", "#FFD84D", "#36D39A", "#40BFFF", "#AF89FF", "#FFFFFF",
        ] {
            let selected = c[key] == hex;
            line = line.child(
                Self::control(t, hex, false, cx, move |s| s.save(key, json!(hex)))
                    .px_0()
                    .size(px(30.))
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(if selected {
                        t.pick(BLUE, 0x76baff)
                    } else {
                        t.line()
                    }))
                    .child(
                        div()
                            .size(px(21.))
                            .rounded_full()
                            .bg(rgb(u32::from_str_radix(&hex[1..], 16).unwrap())),
                    ),
            );
        }
        line
    }
    fn effects(&self, t: Theme, c: &Value, cx: &mut Context<Self>) -> Div {
        let flash = self.section == Section::Flash;
        let opacity = [
            ("40%", json!(0.4)),
            ("70%", json!(0.7)),
            ("92%", json!(0.92)),
            ("100%", json!(1.0)),
        ];
        let body = if flash {
            column()
                .child(Self::switch(t, c, cx, "启用闪屏", "showFlash"))
                .child(Self::styles(t, c, cx).mt_3().mb_2())
                .child(Self::colors(t, c, cx, "defaultFlashColor"))
                .child(Self::choices(
                    t,
                    c,
                    cx,
                    "边缘亮度",
                    "defaultFlashEdgeOpacity",
                    opacity,
                ))
                .child(Self::choices(
                    t,
                    c,
                    cx,
                    "单次时长",
                    "defaultFlashDuration",
                    [
                        ("0.5 秒", json!(500)),
                        ("1 秒", json!(1000)),
                        ("2 秒", json!(2000)),
                        ("4 秒", json!(4000)),
                    ],
                ))
        } else {
            let size = c["defaultBarrageFontSize"].as_f64().unwrap_or(28.) as f32;
            let color = u32::from_str_radix(
                c["defaultBarrageColor"]
                    .as_str()
                    .unwrap()
                    .trim_start_matches('#'),
                16,
            )
            .unwrap();
            let sample = column()
                .h(px(96.))
                .my_2()
                .rounded_lg()
                .items_center()
                .bg(rgb(0x121723))
                .when(c["defaultBarrageLane"] == "middle", |d| d.justify_center())
                .when(c["defaultBarrageLane"] == "bottom", |d| d.justify_end())
                .child(
                    heading("SNotice   ·   构建完成")
                        .text_size(px(size))
                        .line_height(px(size + 12.))
                        .text_color(rgb(color))
                        .opacity(c["barrageOpacity"].as_f64().unwrap() as f32),
                );
            column()
                .child(Self::switch(t, c, cx, "启用弹幕", "showBarrage"))
                .child(sample)
                .child(Self::colors(t, c, cx, "defaultBarrageColor"))
                .child(Self::choices(
                    t,
                    c,
                    cx,
                    "字号",
                    "defaultBarrageFontSize",
                    [
                        ("20", json!(20)),
                        ("28", json!(28)),
                        ("36", json!(36)),
                        ("48", json!(48)),
                    ],
                ))
                .child(Self::choices(
                    t,
                    c,
                    cx,
                    "不透明度",
                    "barrageOpacity",
                    opacity,
                ))
                .child(Self::choices(
                    t,
                    c,
                    cx,
                    "滚动速度",
                    "defaultBarrageSpeed",
                    [
                        ("慢", json!(80)),
                        ("标准", json!(120)),
                        ("快", json!(240)),
                        ("极速", json!(480)),
                    ],
                ))
                .child(Self::choices(
                    t,
                    c,
                    cx,
                    "弹幕位置",
                    "defaultBarrageLane",
                    [
                        ("顶部", json!("top")),
                        ("中间", json!("middle")),
                        ("底部", json!("bottom")),
                    ],
                ))
        };
        body.child(
            row().mt_4().justify_end().child(
                Self::control(t, "play", true, cx, move |_| {
                    command(if flash { 2 } else { 3 })
                })
                .child(if flash {
                    "播放边缘特效"
                } else {
                    "播放弹幕"
                }),
            ),
        )
    }
    fn sound(t: Theme, c: &Value, cx: &mut Context<Self>) -> Div {
        let mut body = column()
            .child(Self::switch(t, c, cx, "系统通知声音", "showSound"))
            .child(
                row().mt_5().mb_2().child(heading("提示音").flex_1()).child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(t.muted()))
                        .child("试听"),
                ),
            );
        let accent = t.pick(BLUE, 0x78baff);
        for (i, name) in prefs::SOUNDS.into_iter().enumerate() {
            let selected = c["soundName"] == name;
            let label = if i == 0 { "系统默认" } else { name };
            let radio = row()
                .justify_center()
                .size(px(17.))
                .rounded_full()
                .border_2()
                .border_color(rgb(if selected { accent } else { t.muted() }))
                .when(selected, |d| {
                    d.child(div().size(px(9.)).rounded_full().bg(rgb(accent)))
                });
            let choice = Self::control(t, name, false, cx, move |s| {
                s.save("soundName", json!(name))
            })
            .justify_start()
            .gap_3()
            .flex_1()
            .h(px(56.))
            .bg(rgb(if selected {
                t.pick(0xeaf2ff, 0x203853)
            } else {
                t.surface()
            }))
            .child(radio)
            .child(heading(label).w(px(116.)))
            .child(
                div()
                    .text_color(rgb(t.muted()))
                    .child(["系统提示音", "清脆玻璃声", "明亮铃音", "短促气泡音"][i]),
            );
            let play = Self::control(
                t,
                ["play-default", "play-glass", "play-ping", "play-pop"][i],
                false,
                cx,
                move |_| command(8 + i as i32),
            )
            .size(px(32.))
            .px_0()
            .rounded_full()
            .text_size(px(13.))
            .text_color(rgb(accent))
            .child("▶︎");
            body = body.child(
                row()
                    .h(px(65.))
                    .gap_4()
                    .border_b_1()
                    .border_color(rgb(t.line()))
                    .child(choice)
                    .child(play),
            );
        }
        body = body.child(heading("播放音量").mt_5());
        if c["soundName"] == "Default" {
            body.child(
                row()
                    .mt_3()
                    .text_color(rgb(t.muted()))
                    .child("跟随 macOS 系统音量"),
            )
        } else {
            body.child(Self::choices(
                t,
                c,
                cx,
                "提示音音量",
                "soundVolume",
                [
                    ("25%", json!(0.25)),
                    ("50%", json!(0.5)),
                    ("75%", json!(0.75)),
                    ("100%", json!(1.0)),
                ],
            ))
        }
    }
    pub fn refresh_status(&mut self) {
        if matches!(self.section, Section::Triggers) {
            self.status = panel::ask(json!(["triggers"])).unwrap_or_default();
        }
    }
    fn triggers(&self, t: Theme, c: &Value, cx: &mut Context<Self>) -> Div {
        let mut root = column().gap_4();
        for (i, (key, name, icon, color)) in [
            ("http", "HTTP 通知", "◎", BLUE),
            ("multicast", "局域网组播", "◉", 0x069779),
            ("mqtt", "MQTT 订阅", "☷", 0xe56b20),
        ]
        .into_iter()
        .enumerate()
        {
            if self.trigger < 3 && self.trigger != i {
                continue;
            }
            let open = self.trigger == i;
            let address = if i == 0 {
                &c["bind"]
            } else {
                &c[key]["address"]
            };
            let subtitle = match i {
                0 => "POST /api/notify",
                1 => address.as_str().unwrap_or_default(),
                _ => c[key]["filter"].as_str().unwrap_or_default(),
            };
            let mut line = row().gap_3().h(px(62.)).flex_shrink_0().child(
                Self::control(t, key, false, cx, move |s| {
                    s.trigger = if open { usize::MAX } else { i };
                    s.refresh_status()
                })
                .flex_1()
                .min_w_0()
                .justify_start()
                .gap_3()
                .h_full()
                .bg(rgb(t.surface()))
                .child(if open { "‹ 返回" } else { "›" })
                .child(
                    row()
                        .size(px(36.))
                        .justify_center()
                        .rounded_lg()
                        .bg(rgb(color))
                        .text_color(white())
                        .text_size(px(20.))
                        .child(icon),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .font_family("Menlo")
                                .text_color(rgb(t.muted()))
                                .child(subtitle.to_owned()),
                        ),
                ),
            );
            if !open {
                let enabled = c[key]["enabled"] == true;
                let state = if i == 0 {
                    if c["httpOn"] == false {
                        "已关闭"
                    } else {
                        "运行中"
                    }
                } else if !enabled {
                    "已关闭"
                } else {
                    self.status[key].as_str().unwrap_or("已启用")
                };
                line = line.child(div().text_color(rgb(t.muted())).child(state.to_owned()));
                if i != 0 {
                    let mut next = c[key].clone();
                    next["enabled"] = json!(!enabled);
                    line = line.child(
                        Self::control(
                            t,
                            ["", "udp-switch", "mqtt-switch"][i],
                            false,
                            cx,
                            move |s| {
                                s.save(key, next.clone());
                                s.refresh_status()
                            },
                        )
                        .bg(rgb(t.surface()))
                        .child(toggle(t, enabled)),
                    );
                }
            }
            root = root.child(line);
        }
        if self.trigger >= 3 {
            return root;
        }
        if self.trigger == 0 {
            return root.child(Self::http(t, c, cx));
        }
        let mqtt = self.trigger == 2;
        let key = if mqtt { "mqtt" } else { "multicast" };
        let cfg = &c[key];
        let enabled = cfg["enabled"] == true;
        let address = cfg["address"].as_str().unwrap();
        let filter = cfg["filter"].as_str().unwrap();
        let mut next = cfg.clone();
        next["enabled"] = json!(!enabled);
        let state = self.status[key].as_str().unwrap_or("状态未知");
        let color = match state {
            "已订阅" | "监听中" => t.pick(0x09745c, 0x70e2bd),
            "已关闭" => t.muted(),
            _ => t.pick(0xac5600, 0xffbf68),
        };
        let mut form = column().child(
            setting(
                t,
                if mqtt {
                    "启用 MQTT 订阅"
                } else {
                    "启用 UDP 组播"
                },
            )
            .gap_3()
            .child(div().text_color(rgb(color)).child(format!("●  {state}")))
            .child(
                Self::control(t, "enable", false, cx, move |s| {
                    s.save(key, next.clone());
                    s.refresh_status();
                })
                .bg(rgb(t.surface()))
                .px_1()
                .child(toggle(t, enabled)),
            ),
        );
        for (name, value) in [
            (
                if mqtt {
                    "Broker 地址"
                } else {
                    "组播地址与端口"
                },
                address,
            ),
            (
                if mqtt {
                    "订阅主题"
                } else {
                    "来源白名单"
                },
                filter,
            ),
            (
                if mqtt { "传输加密" } else { "网络接口" },
                if !mqtt {
                    "系统默认"
                } else if address.starts_with("mqtts://") {
                    "TLS"
                } else {
                    "未加密"
                },
            ),
        ] {
            form = form.child(
                setting(t, name).child(div().max_w(px(454.)).truncate().child(value.to_owned())),
            );
        }
        let kind = self.trigger as i32;
        let addr = std::ffi::CString::new(address).unwrap();
        let rules = std::ffi::CString::new(filter).unwrap();
        let sample = if mqtt {
            r#"{"title":"门磁","message":"前门已打开","category":"barrage"}"#
        } else {
            r#"{"title":"传感器","message":"温度超过 30 °C"}"#
        };
        root.child(form)
            .child(
                row().justify_end().child(
                    Self::control(t, "edit", true, cx, move |_| unsafe {
                        edit_network(kind, addr.as_ptr(), rules.as_ptr(), apply_network)
                    })
                    .child(if mqtt { "编辑订阅" } else { "编辑组播" }),
                ),
            )
            .child(
                row().justify_between().child(heading("消息示例")).child(
                    Self::control(t, "copy-sample", false, cx, |_| {})
                        .child("复制")
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(sample.to_string()))
                        }),
                ),
            )
            .child(
                div()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(t.pick(0xf1f4f9, 0x19191b)))
                    .font_family("Menlo")
                    .text_size(px(13.))
                    .child(sample),
            )
    }
    fn http(t: Theme, c: &Value, cx: &mut Context<Self>) -> Div {
        let bind = c["bind"].as_str().unwrap();
        let mut addr = bind.parse::<std::net::SocketAddr>().unwrap();
        if addr.ip().is_unspecified() {
            addr.set_ip(if addr.is_ipv4() {
                std::net::Ipv4Addr::LOCALHOST.into()
            } else {
                std::net::Ipv6Addr::LOCALHOST.into()
            });
        }
        let url = format!("http://{addr}/api/notify");
        let example = format!(
            "curl '{url}' \\\n  -H 'Content-Type: application/json' \\\n  -d '{{\"title\":\"SNotice\",\"message\":\"构建完成\"}}'"
        );
        let copy = |id: &'static str, value: String, cx: &mut Context<Self>| {
            Self::control(t, id, false, cx, |_| {})
                .child("复制")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(value.clone()))
                })
        };
        let address = std::ffi::CString::new(bind).unwrap();
        let allow = std::ffi::CString::new(c["allow"].as_str().unwrap()).unwrap();
        column()
            .child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .text_color(rgb(if c["httpOn"] == false {
                                t.muted()
                            } else {
                                t.pick(0x09745c, 0x70e2bd)
                            }))
                            .child(if c["httpOn"] == false {
                                "已关闭"
                            } else {
                                "●  运行中"
                            }),
                    )
                    .child(
                        Self::control(t, "edit", true, cx, move |_| unsafe {
                            edit_network(0, address.as_ptr(), allow.as_ptr(), apply_network)
                        })
                        .child("编辑服务配置"),
                    ),
            )
            .child(
                setting(t, "监听地址").child(
                    bind.parse::<std::net::SocketAddr>()
                        .unwrap()
                        .ip()
                        .to_string(),
                ),
            )
            .child(setting(t, "端口").child(c["port"].to_string()))
            .child(
                setting(t, "IP 白名单").child(
                    div()
                        .max_w(px(420.))
                        .truncate()
                        .child(c["allow"].as_str().unwrap().to_owned()),
                ),
            )
            .child(heading("接口地址").mt_5())
            .child(
                setting(t, "POST")
                    .gap_3()
                    .child(url.clone())
                    .child(copy("url", url, cx)),
            )
            .child(
                row()
                    .mt_5()
                    .justify_between()
                    .child(heading("请求示例"))
                    .child(copy("curl", example.clone(), cx)),
            )
            .child(
                div()
                    .mt_2()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(t.pick(0xf1f4f9, 0x19191b)))
                    .font_family("Menlo")
                    .text_size(px(13.))
                    .child(example),
            )
    }
    fn styles(t: Theme, c: &Value, cx: &mut Context<Self>) -> Div {
        let mut styles = row().gap_2();
        for (i, (value, label)) in prefs::STYLES
            .into_iter()
            .zip(["流光", "呼吸", "双轨", "虚线", "四角", "彩虹"])
            .enumerate()
        {
            let selected = c["defaultEdgeStyle"] == value;
            styles = styles.child(
                Self::control(t, label, false, cx, move |s| {
                    s.save("defaultEdgeStyle", json!(value))
                })
                .flex_col()
                .flex_1()
                .px_0()
                .h(px(84.))
                .gap_1()
                .border_2()
                .border_color(rgb(if selected {
                    t.pick(BLUE, 0x76baff)
                } else {
                    t.pick(0xf1f4f8, 0x353539)
                }))
                .bg(rgb(if selected {
                    t.pick(0xeaf2ff, 0x193c65)
                } else {
                    t.pick(0xf1f4f8, 0x353539)
                }))
                .text_color(rgb(if selected {
                    t.pick(BLUE, 0x76baff)
                } else {
                    t.pick(0x33435a, 0xe5e5ea)
                }))
                .child(screen(i))
                .child(label),
            );
        }
        styles
    }
    fn preferences(&mut self, t: Theme, c: &Value, cx: &mut Context<Self>) -> Div {
        let mut body = column().child(Self::switch(t, c, cx, "允许接收通知", "showNotifications"));
        for (title, key, values, labels) in [
            (
                "显示位置",
                "display",
                prefs::DISPLAYS,
                ["主屏幕", "鼠标所在屏幕", "所有屏幕"],
            ),
            (
                "预览时长",
                "previewSeconds",
                ["2", "4", "8"],
                ["2 秒", "4 秒", "8 秒"],
            ),
        ] {
            let mut line = setting(t, title).gap_1();
            for (val, label) in values.into_iter().zip(labels) {
                let value = if key == "previewSeconds" {
                    json!(val.parse::<u32>().unwrap())
                } else {
                    json!(val)
                };
                line = line.child(
                    Self::control(t, label, c[key] == value, cx, move |s| {
                        s.save(key, value.clone())
                    })
                    .child(label),
                );
            }
            body = body.child(line);
        }

        let state = unsafe { prefs::login_item(-1) };
        prefs::login_status(state);
        body.child(
            setting(t, "登录时启动").child(
                Self::control(t, "login", false, cx, move |s| {
                    if state >= 0 {
                        let result =
                            unsafe { prefs::login_item(i32::from(matches!(state, 0 | 3))) };
                        if result < 0 || result == 3 {
                            s.message = "请将应用移至“应用程序”后重试，并检查系统登录项权限".into();
                        }
                    }
                })
                .gap_2()
                .px_2()
                .bg(rgb(t.surface()))
                .text_color(rgb(t.muted()))
                .child(match state {
                    2 => "待系统批准 · 取消",
                    3 => "尚未注册",
                    0 | 1 => "",
                    _ => "不可用",
                })
                .child(toggle(t, matches!(state, 1 | 2))),
            ),
        )
        .child(heading("通知通道").mt_5())
        .child(Self::switch(t, c, cx, "闪屏", "showFlash"))
        .child(Self::switch(t, c, cx, "弹幕", "showBarrage"))
        .child(Self::switch(t, c, cx, "声音", "showSound"))
    }
}
impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = prefs::current();
        let t = Theme(match self.mode {
            "dark" => true,
            "light" => false,
            _ => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        });
        let mut logo = row()
            .size(px(32.))
            .rounded_lg()
            .justify_center()
            .gap(px(2.))
            .bg(rgb(BLUE));
        for h in [8., 16., 22., 12., 6.] {
            logo = logo.child(div().w(px(2.)).h(px(h)).rounded_full().bg(white()));
        }
        let mut sidebar = column()
            .w(px(176.))
            .h_full()
            .bg(rgb(t.pick(0xf1f4f9, 0x1c1c1e)))
            .p_4()
            .gap_2()
            .child(
                row()
                    .mt_2()
                    .mb_5()
                    .gap_2()
                    .child(logo)
                    .child(heading("SNotice").text_size(px(19.))),
            );
        let current = if OPTIONS.iter().any(|p| p.0 == self.section) {
            Section::General
        } else {
            self.section
        };
        sidebar = sidebar.child(
            Self::control(t, "back-workspace", false, cx, |_| command(1)).child("‹ 返回触发器"),
        );
        for (section, label, icon) in PAGES {
            if section == Section::General {
                sidebar = sidebar.child(div().h(px(12.)));
            }
            sidebar = sidebar.child(
                Self::control(t, icon, current == section, cx, move |s| {
                    let logs = section == Section::Logs;
                    if logs {
                        panel::refresh(false)
                    }
                    s.navigate(logs);
                    s.section = section;
                    s.refresh_status();
                })
                .justify_start()
                .h(px(38.))
                .gap_2()
                .child(div().w(px(18.)).text_size(px(17.)).child(icon))
                .child(label),
            );
        }
        let (next, symbol) = match self.mode {
            "light" => ("dark", "☀︎"),
            "dark" => ("system", "☾"),
            _ => ("light", "◐"),
        };
        sidebar = sidebar.child(div().flex_1()).child(
            row().child(
                Self::control(t, "appearance", false, cx, move |s| {
                    s.save("appearance", json!(next));
                    s.mode = appearance();
                })
                .text_size(px(20.))
                .child(symbol),
            ),
        );
        let title = PAGES.iter().find(|p| p.0 == current).unwrap().1;
        let content = match self.section {
            Section::General => self.preferences(t, &c, cx),
            Section::Flash | Section::Barrage => self.effects(t, &c, cx),
            Section::Sound => Self::sound(t, &c, cx),
            Section::Triggers => self.triggers(t, &c, cx),
            Section::Logs => self.history(t, cx),
        };
        row()
            .size_full()
            .bg(rgb(t.surface()))
            .text_color(rgb(t.pick(0x172438, 0xf5f5f7)))
            .text_size(px(14.))
            .line_height(px(21.))
            .child(sidebar)
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .p(px(26.))
                    .gap_4()
                    .child(heading(title).text_size(px(23.)).line_height(px(32.)))
                    .when(current == Section::General, |d| {
                        let mut tabs = row().gap_2();
                        for (section, label) in OPTIONS {
                            tabs = tabs.child(
                                Self::control(t, label, self.section == section, cx, move |s| {
                                    s.section = section
                                })
                                .child(label),
                            );
                        }
                        d.child(tabs)
                    })
                    .child(if current == Section::Logs {
                        content.into_any_element()
                    } else {
                        div()
                            .id(("settings-scroll", self.section as usize))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(content)
                            .into_any_element()
                    })
                    .when(!self.message.is_empty(), |d| {
                        d.child(
                            div()
                                .text_color(rgb(t.danger()))
                                .child(self.message.clone()),
                        )
                    }),
            )
    }
}
