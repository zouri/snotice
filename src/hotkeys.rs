use crate::{hooks, prefs, triggers};
use serde_json::{Value, json};
use std::collections::HashSet;

unsafe extern "C" {
    fn set_hotkey(tag: i32, enable: bool) -> bool;
}

// Carbon modifier bits leave the low byte free for the ANSI virtual key code.
pub fn tag(rule: &Value) -> Option<i32> {
    let mut key = rule["shortcut"].as_str()?;
    let mut flags = 0;
    for (symbol, bit) in [('⌃', 4096), ('⌥', 2048), ('⇧', 512), ('⌘', 256)] {
        if let Some(rest) = key.strip_prefix(symbol) {
            flags |= bit;
            key = rest;
        }
    }
    if flags & !512 == 0 || key.len() != 1 {
        return None;
    }
    // kVK_ANSI_A ... kVK_ANSI_Z, then kVK_ANSI_0 ... kVK_ANSI_9.
    const CODES: [i32; 36] = [
        0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16,
        6, 29, 18, 19, 20, 21, 23, 22, 26, 28, 25,
    ];
    Some(flags | CODES["ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".find(key)?])
}

pub fn apply(active: &mut HashSet<i32>, rules: &Value, save: bool) -> Result<Vec<String>, String> {
    let mut wanted = HashSet::new();
    let mut failed = Vec::new();
    let mut added = Vec::new();
    let result = (|| {
        for rule in rules
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["type"] == 3 && r["enabled"] == true)
        {
            let id = tag(rule).ok_or("快捷键无效")?;
            if !active.contains(&id) {
                if !unsafe { set_hotkey(id, true) } {
                    let msg = format!("无法注册快捷键 {}，可能已被占用", rule["shortcut"]);
                    if save {
                        return Err(msg);
                    }
                    eprintln!("{msg}");
                    failed.push(rule["shortcut"].as_str().unwrap().to_owned());
                    continue;
                }
                added.push(id);
            }
            wanted.insert(id);
        }
        if save {
            prefs::set("hooks", rules.clone())?;
        }
        Ok(failed)
    })();
    // Keep previous bindings until both registration and persistence succeed.
    if result.is_ok() {
        for &id in active.difference(&wanted) {
            unsafe {
                set_hotkey(id, false);
            }
        }
        *active = wanted;
    } else {
        for id in added {
            unsafe {
                set_hotkey(id, false);
            }
        }
    }
    result
}

pub fn fire(id: i32) {
    let config = prefs::current();
    let Some(rule) = config["hooks"]
        .as_array()
        .and_then(|rules| {
            rules
                .iter()
                .find(|r| r["type"] == 3 && r["enabled"] == true && tag(r) == Some(id))
        })
        .cloned()
    else {
        return;
    };
    let Ok(runtime) = triggers::runtime() else {
        return;
    };
    runtime.spawn(async move {
        let start = std::time::Instant::now();
        let (code, _) = hooks::fire(&rule, &json!({}), &config, &triggers::PENDING).await;
        prefs::record(prefs::RequestLog {
            http: None,
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            code,
            method: "HOTKEY".into(),
            path: rule["shortcut"].as_str().unwrap().into(),
            peer: "本机".into(),
            hook: rule["id"].as_str().map(str::to_owned),
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_canonical_and_unique_when_enabled() {
        let mut rule = json!({"type":3,"id":"break","name":"休息","enabled":true,
            "shortcut":"⌥⌘N","fields":[],"fx":[0],"body":"休息一下","cfg":{}});
        assert_eq!(tag(&rule), Some(2048 | 256 | 45));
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
        assert_eq!(tag(&rule), Some(4096 | 512 | 29));
        rule["fields"] = json!([["name", "example", true]]);
        assert!(hooks::validate(&json!([rule])).is_err());
    }
}
