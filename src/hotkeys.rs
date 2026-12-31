use crate::{hooks, prefs, triggers};
use serde_json::{Value, json};
use std::collections::HashSet;

fn tag(rule: &Value) -> Option<i32> {
    snotice_core::Shortcut::parse(rule["shortcut"].as_str()?)
        .and_then(crate::platform::shortcut_tag)
}
pub fn apply(active: &mut HashSet<i32>, rules: &Value, save: bool) -> Result<Vec<String>, String> {
    reconcile(
        active,
        rules,
        crate::platform::desktop(),
        crate::platform::set_hotkey,
        save.then_some(|| prefs::set("hooks", rules.clone())),
    )
}

fn reconcile(
    active: &mut HashSet<i32>,
    rules: &Value,
    desktop: crate::platform::Desktop,
    mut register: impl FnMut(i32, bool) -> bool,
    save: Option<impl FnOnce() -> Result<(), String>>,
) -> Result<Vec<String>, String> {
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
            if !desktop.shortcuts() {
                // Keep existing X11 rules editable when opening the same config on Wayland.
                failed.push(rule["shortcut"].as_str().unwrap_or_default().to_owned());
                continue;
            }
            let id = tag(rule).ok_or("快捷键无效")?;
            if !active.contains(&id) {
                if !register(id, true) {
                    let label =
                        desktop.shortcut_label(rule["shortcut"].as_str().unwrap_or_default());
                    let msg = format!("无法注册快捷键 {label}，可能已被占用");
                    if save.is_some() {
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
        if let Some(save) = save {
            save()?;
        }
        Ok(failed)
    })();
    // Keep previous bindings until both registration and persistence succeed.
    if result.is_ok() {
        for &id in active.difference(&wanted) {
            register(id, false);
        }
        *active = wanted;
    } else {
        for id in added {
            register(id, false);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Desktop;

    #[test]
    fn equivalent_notation_preserves_the_registration() {
        let existing = tag(&json!({"shortcut":"⌃⌥N"})).unwrap();
        let mut active = HashSet::from([existing]);
        let rules = json!([{"type":3,"enabled":true,"shortcut":"Alt+Ctrl+n"}]);
        let result = reconcile(
            &mut active,
            &rules,
            Desktop::Windows,
            |_, _| panic!("unexpected rebind"),
            Some(|| Ok(())),
        );
        assert!(result.unwrap().is_empty());
        assert_eq!(active, HashSet::from([existing]));
    }

    #[test]
    fn save_or_registration_failure_keeps_original_bindings() {
        let old = tag(&json!({"shortcut":"Ctrl+N"})).unwrap();
        let new = tag(&json!({"shortcut":"Ctrl+M"})).unwrap();
        let conflict = tag(&json!({"shortcut":"Ctrl+Meta+K"})).unwrap();
        let rules = json!([{"type":3,"enabled":true,"shortcut":"Ctrl+M"},{"type":3,"enabled":true,"shortcut":"⌃⌘K"}]);
        for occupied in [true, false] {
            let mut active = HashSet::from([old]);
            let mut registered = active.clone();
            let result = reconcile(
                &mut active,
                &rules,
                Desktop::Windows,
                |id, enable| {
                    if enable {
                        (!occupied || id != conflict) && registered.insert(id)
                    } else {
                        registered.remove(&id)
                    }
                },
                Some(|| {
                    assert!(!occupied);
                    Err("save failed".into())
                }),
            );
            let error = result.unwrap_err();
            assert!(error.contains(if occupied {
                "Ctrl+Win+K"
            } else {
                "save failed"
            }));
            assert_eq!(active, HashSet::from([old]));
            assert!(!registered.contains(&new));
            assert_eq!(registered, active);
        }
    }
}
