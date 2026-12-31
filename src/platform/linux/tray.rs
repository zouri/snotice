use ksni::{
    blocking::{Handle, TrayMethods},
    menu::{MenuItem, StandardItem},
};
use std::sync::OnceLock;

#[derive(Default)]
struct Tray {
    receiving: bool,
    sound: bool,
}
static TRAY: OnceLock<Handle<Tray>> = OnceLock::new();
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "net.zouri.snotice".into()
    }
    fn title(&self) -> String {
        if self.receiving {
            "SNotice"
        } else {
            "SNotice · 已暂停接收"
        }
        .into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let Ok(icon) = image::load_from_memory(include_bytes!(
            "../../../assets/icons/menubar_template@2x.png"
        )) else {
            return vec![];
        };
        let icon = icon.to_rgba8();
        vec![ksni::Icon {
            width: icon.width() as i32,
            height: icon.height() as i32,
            data: icon
                .pixels()
                .flat_map(|p| [p[3], p[0], p[1], p[2]])
                .collect(),
        }]
    }
    fn activate(&mut self, _: i32, _: i32) {
        crate::command(1)
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |tag, label: &str| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |_: &mut Self| crate::command(tag)),
                ..Default::default()
            }
            .into()
        };
        vec![
            item(1, "打开主界面"),
            MenuItem::Separator,
            item(
                14,
                if self.receiving {
                    "暂停接收"
                } else {
                    "恢复接收"
                },
            ),
            item(15, if self.sound { "静音" } else { "恢复声音" }),
            MenuItem::Separator,
            item(19, "退出 SNotice"),
        ]
    }
}
pub fn install() -> Result<(), String> {
    if crate::platform::desktop() == crate::platform::Desktop::Headless {
        return Err("需要 X11 或 Wayland 图形会话".into());
    }
    if super::x11() {
        super::x11::init().map_err(|e| e.to_string())?;
    }
    let tray = Tray::default()
        .spawn()
        .map_err(|e| format!("无法启动系统托盘，请检查 StatusNotifierItem 支持：{e}"))?;
    TRAY.set(tray).map_err(|_| "托盘已创建".into())
}
pub fn refresh_tray() {
    if let Some(handle) = TRAY.get() {
        let cfg = crate::prefs::current();
        handle.update(|t| {
            t.receiving = cfg["showNotifications"] == true;
            t.sound = cfg["showSound"] == true;
        });
    }
}
