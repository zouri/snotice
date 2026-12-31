use crate::{hooks, prefs, triggers};
use serde_json::{Value, json};
use std::collections::HashSet;

fn tag(rule: &Value) -> Option<i32> {
    snotice_core::Shortcut::parse(rule["shortcut"].as_str()?)
        .and_then(crate::platform::shortcut_tag)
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
            if !crate::platform::desktop().shortcuts() {
                // Keep existing X11 rules editable when opening the same config on Wayland.
                failed.push(rule["shortcut"].as_str().unwrap_or_default().to_owned());
                continue;
            }
            let id = tag(rule).ok_or("快捷键无效")?;
            if !active.contains(&id) {
                if !crate::platform::set_hotkey(id, true) {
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
            crate::platform::set_hotkey(id, false);
        }
        *active = wanted;
    } else {
        for id in added {
            crate::platform::set_hotkey(id, false);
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

#[cfg(target_os = "macos")]
#[test]
fn carbon_key_codes() {
    assert_eq!(tag(&json!({"shortcut":"⌥⌘N"})), Some(2048 | 256 | 45));
    assert_eq!(tag(&json!({"shortcut":"⌃⇧0"})), Some(4096 | 512 | 29));
}
