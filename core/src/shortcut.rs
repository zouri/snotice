use crate::desktop::Desktop;
use std::fmt;

const SYMBOLS: [char; 4] = ['⌃', '⌥', '⇧', '⌘'];

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Shortcut {
    // Control, Alt, Shift, Meta. Platform key codes never enter the saved rule.
    pub modifiers: [bool; 4],
    pub key: char,
}

impl Shortcut {
    pub fn new(modifiers: [bool; 4], key: &str) -> Option<Self> {
        let [ctrl, alt, _, meta] = modifiers;
        let [byte] = key.as_bytes() else { return None };
        ((ctrl || alt || meta) && byte.is_ascii_alphanumeric()).then(|| Self {
            modifiers,
            key: char::from(byte.to_ascii_uppercase()),
        })
    }

    pub fn parse(mut text: &str) -> Option<Self> {
        if text.chars().any(char::is_control) {
            return None;
        }
        if let Some((prefix, key)) = text.rsplit_once('+') {
            let mut modifiers = [false; 4];
            for name in prefix.split('+') {
                let index = match name.trim().to_ascii_lowercase().as_str() {
                    "ctrl" | "control" => 0,
                    "alt" | "option" => 1,
                    "shift" => 2,
                    "meta" | "cmd" | "command" | "win" | "super" => 3,
                    _ => return None,
                };
                if modifiers[index] {
                    return None;
                }
                modifiers[index] = true;
            }
            return Self::new(modifiers, key.trim());
        }
        // Legacy rules used ordered macOS symbols followed by an uppercase key.
        let modifiers = SYMBOLS.map(|symbol| {
            if let Some(rest) = text.strip_prefix(symbol) {
                text = rest;
                true
            } else {
                false
            }
        });
        let shortcut = Self::new(modifiers, text)?;
        text.starts_with(shortcut.key).then_some(shortcut)
    }

    fn write_names(&self, f: &mut impl fmt::Write, meta: &str) -> fmt::Result {
        for (active, name) in self
            .modifiers
            .into_iter()
            .zip(["Ctrl", "Alt", "Shift", meta])
        {
            if active {
                write!(f, "{name}+")?
            }
        }
        write!(f, "{}", self.key)
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_names(f, "Meta")
    }
}

impl Desktop {
    pub fn default_shortcut(self) -> &'static str {
        if self == Self::MacOS {
            "Alt+Meta+N"
        } else {
            "Ctrl+Alt+N"
        }
    }

    pub fn shortcut_label(self, text: &str) -> String {
        let Some(shortcut) = Shortcut::parse(text) else {
            return text.to_owned();
        };
        let mut label = String::new();
        if self == Self::MacOS {
            for (active, symbol) in shortcut.modifiers.into_iter().zip(SYMBOLS) {
                if active {
                    label.push(symbol)
                }
            }
            label.push(shortcut.key);
        } else {
            let meta = if self == Self::Windows {
                "Win"
            } else {
                "Super"
            };
            shortcut.write_names(&mut label, meta).unwrap();
        }
        label
    }

    pub fn shortcut_hint(self) -> &'static str {
        match self {
            Self::MacOS => "请按住 Control、Option 或 Command 中的至少一个，再按字母或数字键",
            Self::Windows => "请按住 Ctrl、Alt 或 Win 中的至少一个，再按字母或数字键",
            _ => "请按住 Ctrl、Alt 或 Super 中的至少一个，再按字母或数字键",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks;

    #[test]
    fn recorded_shortcuts_round_trip_on_all_desktops() {
        let mut seen = std::collections::HashSet::new();
        for mask in 0..16 {
            let flags = [1, 2, 4, 8].map(|bit| mask & bit != 0);
            for key in ('a'..='z').chain('0'..='9') {
                let value = Shortcut::new(flags, &key.to_string());
                if matches!(mask, 0 | 4) {
                    assert!(value.is_none());
                    continue;
                }
                let shortcut = value.unwrap();
                let stored = shortcut.to_string();
                assert!(stored.is_ascii());
                assert!(seen.insert(stored.clone()));
                assert_eq!(Shortcut::parse(&stored), value);
                for desktop in [Desktop::MacOS, Desktop::Windows, Desktop::X11] {
                    assert_eq!(Shortcut::parse(&desktop.shortcut_label(&stored)), value);
                }
            }
        }
        assert_eq!(seen.len(), 14 * 36);
    }

    #[test]
    fn aliases_normalize_without_losing_modifiers() {
        for text in [
            "⌥⌘N",
            "Alt+Win+N",
            "Super+Alt+n",
            "Option + Command + N",
            "cmd+alt+n",
        ] {
            assert_eq!(Shortcut::parse(text).unwrap().to_string(), "Alt+Meta+N");
        }
        for invalid in [
            "Ctrl++N",
            "Ctrl+\nN",
            "Shift+N",
            "Alt+",
            "Ctrl+ab",
            "Ctrl+空",
            "Ctrl+Control+N",
            "Win+Meta+N",
            "Ctrl+⌘N",
            "Ctrl+F1",
        ] {
            assert_eq!(Shortcut::parse(invalid), None);
        }
    }
    use serde_json::json;

    #[test]
    fn shortcuts_are_canonical_and_unique_when_enabled() {
        let mut rule = json!({"type":3,"id":"break","name":"休息","enabled":true,
            "shortcut":"⌥⌘N","fields":[],"fx":[0],"body":"休息一下","cfg":{}});
        hooks::validate(&json!([rule])).unwrap();
        let mut other = rule.clone();
        other["id"] = json!("second");
        other["name"] = json!("提醒");
        assert!(hooks::validate(&json!([rule, other])).is_err());
        other["shortcut"] = json!("Meta+Alt+n");
        assert!(hooks::validate(&json!([rule, other])).is_err());
        other["enabled"] = json!(false);
        hooks::validate(&json!([rule, other])).unwrap();
        for bad in ["N", "⇧N", "⌘", "⌘⌘N", "⌘⌥N", "⌘n", "⌘AB"] {
            rule["shortcut"] = json!(bad);
            assert!(hooks::validate(&json!([rule])).is_err());
        }
        rule["shortcut"] = json!("⌃⇧0");
        rule["fields"] = json!([["name", "example", true]]);
        assert!(hooks::validate(&json!([rule])).is_err());
    }
}
