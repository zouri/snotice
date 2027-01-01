//! Session support is independent of user preferences and OS permission grants.
use crate::hooks::{channel_enabled, valid_animation};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    MacOS,
    Windows,
    X11,
    Wayland,
    Headless,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Native,
    Overlay,
    Audio,
}

// Indexes are the stable effect IDs stored in trigger configurations.
const CATEGORIES: [&str; 6] = [
    "",
    "flash_edge",
    "flash_full",
    "barrage",
    "sound",
    "animation",
];

impl Desktop {
    pub fn terminal_jump(self) -> bool {
        self == Self::MacOS
    }
    pub fn codex_integration(self) -> bool {
        self == Self::MacOS
    }
    pub fn overlays(self) -> bool {
        matches!(self, Self::MacOS | Self::Windows | Self::X11)
    }
    pub fn shortcuts(self) -> bool {
        matches!(self, Self::MacOS | Self::Windows | Self::X11)
    }
    pub fn notification_duration(self) -> bool {
        self == Self::MacOS
    }
    pub fn login_startup(self) -> bool {
        self != Self::Headless
    }
    pub fn custom_movies(self) -> bool {
        self == Self::MacOS
    }
    pub fn effect_ids(self) -> &'static [usize] {
        if self.overlays() {
            &[0, 1, 2, 3, 4, 5]
        } else if self == Self::Wayland {
            &[0, 4]
        } else {
            &[]
        }
    }
    fn resolve(self, id: usize, animation: &Value) -> Result<Route, &'static str> {
        if !self.effect_ids().contains(&id) {
            return Err("当前桌面不支持此通知效果");
        }
        match id {
            0 => Ok(Route::Native),
            1..=3 if self == Self::MacOS => Ok(Route::Native),
            1..=3 => Ok(Route::Overlay),
            4 => Ok(Route::Audio),
            5 => {
                let asset = animation
                    .as_str()
                    .filter(|s| valid_animation(s))
                    .ok_or("无效的动画素材")?;
                if self.custom_movies() {
                    Ok(Route::Native)
                } else if asset.starts_with("builtin:") {
                    Ok(Route::Overlay)
                } else {
                    Err("当前桌面不支持自定义 MOV")
                }
            }
            _ => Err("未知通知效果"),
        }
    }
    pub fn route(self, payload: &Value) -> Result<Route, &'static str> {
        let id = CATEGORIES
            .iter()
            .position(|name| payload["category"] == *name)
            .ok_or("未知通知效果")?;
        self.resolve(id, &payload["animation"])
    }
    pub fn rule_issue(self, rule: &Value, config: &Value) -> Option<&'static str> {
        if rule["type"] == 3 && !self.shortcuts() {
            return Some("当前桌面不支持全局快捷键");
        }
        rule["fx"].as_array()?.iter().find_map(|v| {
            let id = v.as_u64()?;
            if !channel_enabled(id, config) {
                return None;
            }
            self.resolve(id as usize, &rule["cfg"]["animation"]).err()
        })
    }
    /// Only report missing files from a successfully loaded library. Delivery
    /// still resolves the actual file, which may change after this snapshot.
    pub fn compatibility_issue(
        self,
        rule: &Value,
        config: &Value,
        sounds: &Value,
        movies: &Value,
    ) -> Option<&'static str> {
        if let Some(issue) = self.rule_issue(rule, config) {
            return Some(issue);
        }
        let missing = |files: &Value, file: &str| {
            files
                .as_array()
                .is_some_and(|items| !items.iter().any(|v| v == file))
        };
        rule["fx"].as_array()?.iter().find_map(|effect| {
            let id = effect.as_u64()?;
            if !channel_enabled(id, config) {
                return None;
            }
            use crate::tones::Tone;
            match id {
                4 => match Tone::parse(rule["cfg"]["tone"].as_str()?).ok()? {
                    Tone::System(file) if missing(&sounds["system"], file) => {
                        Some("系统提示音缺失，请改选内置提示音")
                    }
                    Tone::Custom(file) if missing(&sounds["custom"], file) => {
                        Some("自定义提示音缺失，请重新导入或更换")
                    }
                    _ => None,
                },
                5 => {
                    let file = rule["cfg"]["animation"].as_str()?.strip_prefix("custom:")?;
                    missing(&movies["custom"], file).then_some("动画文件缺失，请重新导入或更换")
                }
                _ => None,
            }
        })
    }
    pub fn capabilities(self) -> Value {
        let session = match self {
            Self::MacOS => "macos",
            Self::Windows => "windows",
            Self::X11 => "x11",
            Self::Wayland => "wayland",
            Self::Headless => "headless",
        };
        json!({
            "session": session,
            "effectIds": self.effect_ids(),
            "globalShortcuts": self.shortcuts(),
            "customMovies": self.custom_movies(),
            "overlays": self.overlays(),
            "notificationDuration": self.notification_duration(),
            "loginStartup": self.login_startup(),
            "reducedMotionSource": match self {
                Self::MacOS | Self::Windows => "system",
                Self::X11 => "environment",
                Self::Wayland | Self::Headless => "none",
            }
        })
    }
}

#[test]
fn migrated_assets_are_checked_without_rewriting_the_rule() {
    let rule = json!({"fx":[4,5],"cfg":{"tone":"system:Ping.aiff","animation":"custom:intro.mov"}});
    let original = rule.clone();
    let empty = json!({"system":[], "custom":[]});
    let sounds = json!({"system":["Ping.aiff"]});
    let movies = json!({"custom":["intro.mov"]});
    let mac = Desktop::MacOS;
    let cfg = json!({});
    assert_eq!(
        mac.compatibility_issue(&rule, &cfg, &empty, &movies),
        Some("系统提示音缺失，请改选内置提示音")
    );
    assert_eq!(
        mac.compatibility_issue(&rule, &cfg, &sounds, &empty),
        Some("动画文件缺失，请重新导入或更换")
    );
    assert_eq!(mac.compatibility_issue(&rule, &cfg, &sounds, &movies), None);
    assert_eq!(
        mac.compatibility_issue(&rule, &cfg, &Value::Null, &Value::Null),
        None
    );
    for desktop in [Desktop::Windows, Desktop::X11, Desktop::Wayland] {
        assert_eq!(
            desktop.compatibility_issue(&rule, &cfg, &empty, &empty),
            desktop.rule_issue(&rule, &cfg)
        );
        assert_eq!(
            desktop.compatibility_issue(
                &rule,
                &json!({"showAnimation":false,"showSound":false}),
                &empty,
                &empty
            ),
            None
        );
    }
    assert_eq!(rule, original);
}

#[test]
fn builtin_and_external_sounds_have_distinct_dependencies() {
    let sounds = json!({"custom":[], "system":["bell.wav"]});
    for (tone, missing) in [
        ("builtin:chime", false),
        ("custom:bell.wav", true),
        ("system:bell.wav", false),
    ] {
        let rule = json!({"fx":[4],"cfg":{"tone":tone}});
        assert_eq!(
            Desktop::Wayland
                .compatibility_issue(&rule, &json!({}), &sounds, &Value::Null)
                .is_some(),
            missing
        );
    }
}

#[test]
fn capabilities_describe_support_not_user_preferences() {
    for (desktop, source) in [
        (Desktop::MacOS, "system"),
        (Desktop::Windows, "system"),
        (Desktop::X11, "environment"),
        (Desktop::Wayland, "none"),
        (Desktop::Headless, "none"),
    ] {
        let caps = desktop.capabilities();
        assert_eq!(caps["reducedMotionSource"], source);
        assert_eq!(caps["overlays"], desktop.effect_ids().contains(&1));
        assert_eq!(caps["notificationDuration"], desktop == Desktop::MacOS);
        assert_eq!(caps["loginStartup"], desktop != Desktop::Headless);
    }
}

#[test]
fn only_macos_schedules_notification_removal() {
    assert!(Desktop::MacOS.notification_duration());
    for desktop in [Desktop::Windows, Desktop::X11, Desktop::Wayland] {
        assert!(!desktop.notification_duration());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_advertised_effect_has_a_route() {
        for desktop in [
            Desktop::MacOS,
            Desktop::Windows,
            Desktop::X11,
            Desktop::Wayland,
            Desktop::Headless,
        ] {
            for (id, category) in CATEGORIES.iter().enumerate() {
                let payload = json!({"category":category,"animation":"builtin:speed"});
                assert_eq!(
                    desktop.route(&payload).is_ok(),
                    desktop.effect_ids().contains(&id)
                );
            }
            assert!(desktop.route(&json!({"category":"unknown"})).is_err());
            assert!(
                desktop
                    .route(&json!({"category":"animation","animation":"builtin:unknown"}))
                    .is_err()
            );
        }
    }
    #[test]
    fn screen_effects_use_native_panels_only_on_macos() {
        for category in ["flash_edge", "flash_full", "barrage"] {
            let payload = json!({"category": category});
            assert_eq!(Desktop::MacOS.route(&payload), Ok(Route::Native));
            for desktop in [Desktop::Windows, Desktop::X11] {
                assert_eq!(desktop.route(&payload), Ok(Route::Overlay));
            }
            assert!(Desktop::Wayland.route(&payload).is_err());
        }
    }

    #[test]
    fn imported_rules_respect_channel_switches() {
        let rule = json!({"type":0,"fx":[0,5],"cfg":{"animation":"custom:demo.mov"}});
        assert!(Desktop::MacOS.rule_issue(&rule, &json!({})).is_none());
        for desktop in [Desktop::Windows, Desktop::X11, Desktop::Wayland] {
            assert!(desktop.rule_issue(&rule, &json!({})).is_some());
            assert!(
                desktop
                    .rule_issue(&rule, &json!({"showAnimation":false}))
                    .is_none()
            );
        }
        let clip = json!({"category":"animation","animation":"builtin:dragon"});
        assert_eq!(Desktop::MacOS.route(&clip), Ok(Route::Native));
        assert_eq!(Desktop::Windows.route(&clip), Ok(Route::Overlay));
        assert!(Desktop::Wayland.route(&clip).is_err());
        assert!(
            Desktop::Wayland
                .rule_issue(&json!({"type":3,"fx":[0]}), &json!({}))
                .is_some()
        );
    }

    #[test]
    fn mixed_rules_have_the_same_result_in_the_editor_preview_and_delivery() {
        use crate::{hooks::render, notification::config};
        for (id, switch) in [
            (1, "showFlash"),
            (2, "showFlash"),
            (3, "showBarrage"),
            (5, "showAnimation"),
        ] {
            let rule = json!({"name":"demo","type":0,"fields":[],"body":"hello","fx":[0,id],"cfg":{"animation":"custom:sample.mov"}});
            for desktop in [
                Desktop::MacOS,
                Desktop::Windows,
                Desktop::X11,
                Desktop::Wayland,
            ] {
                for enabled in [false, true] {
                    let mut cfg = config(0);
                    cfg[switch] = json!(enabled);
                    let supported = !enabled
                        || desktop == Desktop::MacOS
                        || (desktop != Desktop::Wayland && id != 5);
                    assert_eq!(desktop.rule_issue(&rule, &cfg).is_none(), supported);
                    for input in [None, Some(&json!({}))] {
                        let messages = render(&rule, input, &cfg).unwrap();
                        assert_eq!(messages.len(), if enabled { 2 } else { 1 });
                        assert_eq!(messages.iter().all(|p| desktop.route(p).is_ok()), supported);
                    }
                }
            }
        }
    }
}
