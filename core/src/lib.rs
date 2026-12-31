#![forbid(unsafe_code)]
pub mod desktop;
pub mod effects;
pub mod hooks;
pub mod notification;
pub mod storage;
pub mod tones;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Shortcut {
    pub modifiers: [bool; 4],
    pub key: char,
}

impl Shortcut {
    pub fn parse(mut text: &str) -> Option<Self> {
        let modifiers = ['⌃', '⌥', '⇧', '⌘'].map(|symbol| {
            if let Some(rest) = text.strip_prefix(symbol) {
                text = rest;
                true
            } else {
                false
            }
        });
        let [ctrl, alt, _, meta] = modifiers;
        let key = text.chars().next()?;
        (text.len() == 1
            && (ctrl || alt || meta)
            && (key.is_ascii_uppercase() || key.is_ascii_digit()))
        .then_some(Self { modifiers, key })
    }
}

#[cfg(test)]
mod tests {
    use crate::hooks;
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
