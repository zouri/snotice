//! Map lifecycle events to the text fields declared by an HTTP trigger.
use serde_json::{Value, json};

const MANAGED: &str = " agent-hook codex --managed ";
const EVENTS: [(&str, &str, &str); 2] = [
    ("Stop", "codex_turn_", "本轮执行结束"),
    ("PermissionRequest", "codex_auth_", "正在等待授权"),
];
// Only used to remove obsolete managed commands on repair or uninstall.
const LEGACY_EVENTS: [&str; 4] = [
    "SessionStart",
    "UserPromptSubmit",
    "Interrupt",
    "SessionEnd",
];

fn managed_id(id: &str, prefix: &str) -> bool {
    if prefix.is_empty() {
        return id == "state";
    }
    id.strip_prefix(prefix)
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

// Only touch our command handlers, even if the user added siblings to our group.
pub fn remove_managed(doc: &mut Value) -> Result<usize, String> {
    let root = doc.as_object_mut().ok_or("hooks.json 顶层必须是对象")?;
    if !root.contains_key("hooks") {
        return Ok(0);
    }
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("hooks.json 的 hooks 必须是对象")?;
    let mut found = 0;
    for (event, prefix, _) in EVENTS
        .into_iter()
        .chain(LEGACY_EVENTS.map(|name| (name, "", "")))
    {
        let mut removed = false;
        if let Some(groups) = hooks.get_mut(event) {
            let groups = groups
                .as_array_mut()
                .ok_or_else(|| format!("{event} 必须是数组"))?;
            for group in groups.iter_mut() {
                let handlers = group
                    .get_mut("hooks")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| format!("{event} 的 hooks 必须是数组"))?;
                let before = handlers.len();
                handlers.retain(|h| {
                    !(h["type"] == "command"
                        && h["command"]
                            .as_str()
                            .and_then(|s| s.rsplit_once(MANAGED))
                            .is_some_and(|(exe, id)| {
                                let quoted = (exe.starts_with('\'') && exe.ends_with('\''))
                                    || (exe.starts_with('"') && exe.ends_with('"'));
                                quoted
                                    && managed_id(
                                        id.strip_prefix("--review ").unwrap_or(id),
                                        prefix,
                                    )
                            }))
                });
                if before != handlers.len() {
                    removed = true;
                    if handlers.is_empty() && group.as_object().unwrap().len() == 1 {
                        *group = Value::Null;
                    }
                }
            }
            groups.retain(|g| !g.is_null());
            if removed {
                found += 1;
                if groups.is_empty() {
                    hooks.remove(event);
                }
            }
        }
    }
    Ok(found)
}

pub fn append_managed(
    doc: &mut Value,
    rules: &mut Value,
    executable: &str,
    new_id: impl Fn() -> String,
) -> Result<(), String> {
    let hooks = doc
        .as_object_mut()
        .ok_or("hooks.json 顶层必须是对象")?
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("hooks.json 的 hooks 必须是对象")?;
    let list = rules.as_array_mut().ok_or("触发器列表无效")?;
    for (event, prefix, message) in EVENTS {
        let id = if let Some(rule) = list
            .iter()
            .find(|r| r["type"] == 0 && r["id"].as_str().is_some_and(|id| managed_id(id, prefix)))
        {
            codex(&json!({"hook_event_name":event}), rule)
                .map_err(|_| format!("请检查 {} 的字段", rule["name"]))?;
            rule["id"].as_str().unwrap().to_owned()
        } else {
            let id = format!("{prefix}{}", new_id());
            let base = format!("Codex · {message}");
            let mut name = base.clone();
            let mut n = 2;
            while list.iter().any(|r| r["name"] == name) {
                name = format!("{base} ({n})");
                n += 1;
            }
            list.push(json!({"id":id,"name":name,"enabled":true,"type":0,"fx":[0],
                "fields":[["project","SNotice",true],["message",message,true]],
                "body":"{message}","cfg":{"title":"Codex · {project}"}}));
            id
        };
        hooks.entry(event).or_insert_with(|| json!([])).as_array_mut().ok_or("事件必须是数组")?
            .push(json!({"hooks":[{"type":"command","command":format!("{executable}{MANAGED}{id}"),"timeout":3}]}));
    }
    Ok(())
}

pub fn event(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "SessionStart" => ("session_start", "会话开始"),
        "UserPromptSubmit" => ("running", "执行中"),
        "PermissionRequest" => ("permission_request", "正在等待授权"),
        "Stop" => ("turn_end", "本轮执行结束"),
        "SubagentStop" => ("subagent_stop", "子 Agent 已停止"),
        "Interrupt" => ("interrupt", "本轮已中断"),
        "SessionEnd" => ("session_end", "会话结束"),
        _ => return None,
    })
}

pub fn codex(input: &Value, rule: &Value) -> Result<Value, &'static str> {
    let (event, message) = input["hook_event_name"]
        .as_str()
        .and_then(event)
        .ok_or("unsupported Codex event")?;
    let project = input["cwd"]
        .as_str()
        .and_then(|cwd| std::path::Path::new(cwd).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("Codex");
    // Never pass through tool arguments, prompts, transcript paths or model output.
    let mut body = json!({});
    for field in rule["fields"].as_array().ok_or("missing trigger fields")? {
        let key = field[0].as_str().ok_or("invalid trigger field")?;
        let value = match key {
            "agent" => "Codex",
            "event" => event,
            "project" => project,
            "message" => message,
            _ => continue,
        };
        body[key] = json!(value);
    }
    crate::hooks::checked_fields(rule, Some(&body), &mut (0, 0))
        .map_err(|_| "incompatible trigger fields")?;
    Ok(body)
}

pub struct Policy {
    pub group: bool,
    pub quiet: bool,
    pub jump: bool,
}

impl Policy {
    pub fn new(kind: &str, desktop: crate::desktop::Desktop, config: &Value) -> Self {
        let routine = kind != "permission_request";
        Self {
            group: routine && config["codexGroup"] == true,
            quiet: routine && desktop.codex_integration() && config["codexQuiet"] == true,
            jump: desktop.codex_integration() && config["codexJump"] == true,
        }
    }
}

pub fn decorate(payloads: &mut [Value], count: u32, activate_codex: bool) {
    for payload in payloads {
        if payload["category"] == "" && activate_codex {
            payload["activateCodex"] = json!(true);
        }
        if count > 1
            && (payload["category"] == "" || payload["category"] == "barrage")
            && let Some(message) = payload["message"].as_str()
        {
            payload["message"] = json!(format!("{message}（共 {count} 条）"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_prompts_bypass_quiet_and_grouping_but_allow_app_activation() {
        use crate::desktop::Desktop;
        let cfg = json!({"codexQuiet":true,"codexGroup":true,"codexJump":true});
        let normal = Policy::new("turn_end", Desktop::MacOS, &cfg);
        assert!(normal.group && normal.quiet && normal.jump);
        let prompt = Policy::new("permission_request", Desktop::MacOS, &cfg);
        assert!(!prompt.group && !prompt.quiet && prompt.jump);
        let other = Policy::new("turn_end", Desktop::Wayland, &cfg);
        assert!(other.group && !other.quiet && !other.jump);
        let off = Policy::new("turn_end", Desktop::MacOS, &json!({}));
        assert!(!off.group && !off.quiet && !off.jump);
    }

    #[test]
    fn summary_decorates_text_but_only_native_notifications_activate_codex() {
        let mut payloads = ["", "barrage", "flash_edge"]
            .map(|category| json!({"category":category,"message":"完成"}));
        decorate(&mut payloads, 4, true);
        assert_eq!(payloads[0]["activateCodex"], true);
        assert_eq!(payloads[0]["message"], "完成（共 4 条）");
        assert_eq!(payloads[1]["message"], payloads[0]["message"]);
        assert!(payloads[1].get("activateCodex").is_none());
        assert_eq!(
            payloads[2],
            json!({"category":"flash_edge","message":"完成"})
        );
    }

    #[test]
    fn maps_events_without_forwarding_private_fields() {
        let rule = json!({"fields":[["event","",true],["agent","",true],["tool_input","",false]]});
        for (name, event) in [
            ("SessionStart", "session_start"),
            ("PermissionRequest", "permission_request"),
            ("Stop", "turn_end"),
            ("SubagentStop", "subagent_stop"),
            ("Interrupt", "interrupt"),
            ("SessionEnd", "session_end"),
        ] {
            let input = json!({"hook_event_name":name,"tool_input":"private","last_assistant_message":"private"});
            assert_eq!(
                codex(&input, &rule).unwrap(),
                json!({"event":event,"agent":"Codex"})
            );
        }
        assert!(codex(&json!({"hook_event_name":"PreToolUse"}), &rule).is_err());
    }

    #[test]
    fn stop_renders_as_turn_end_not_success() {
        let rule = json!({"name":"demo","fields":[["project","",true],["message","",true]],
            "body":"{project}: {message}","fx":[0,1],"cfg":{}});
        let body = codex(
            &json!({"hook_event_name":"Stop","cwd":"/private/demo/"}),
            &rule,
        )
        .unwrap();
        let batch =
            crate::hooks::render(&rule, Some(&body), &crate::notification::config(0)).unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0]["message"], "demo: 本轮执行结束");
        assert_eq!(batch[1]["category"], "flash_edge");
    }
}
