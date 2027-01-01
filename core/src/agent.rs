//! Map lifecycle events to the text fields declared by an HTTP trigger.
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum AgentId {
    Codex,
    OpenCode,
    DeepSeekHarness,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum EventKind {
    TurnEnd,
    PermissionRequest,
    SessionStart,
    Running,
    SubagentStop,
    Interrupt,
    SessionEnd,
}

use EventKind::*;

impl EventKind {
    pub fn text(self) -> (&'static str, &'static str) {
        match self {
            TurnEnd => ("turn_end", "本轮执行结束"),
            PermissionRequest => ("permission_request", "正在等待授权"),
            SessionStart => ("session_start", "会话开始"),
            Running => ("running", "执行中"),
            SubagentStop => ("subagent_stop", "子 Agent 已停止"),
            Interrupt => ("interrupt", "本轮已中断"),
            SessionEnd => ("session_end", "会话结束"),
        }
    }
}

type Mapping = (&'static str, EventKind, &'static str);
impl AgentId {
    pub const ALL: [Self; 3] = [Self::Codex, Self::OpenCode, Self::DeepSeekHarness];
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == name)
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::DeepSeekHarness => "deepseek-harness",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::DeepSeekHarness => "DeepSeek Harness",
        }
    }
    fn mappings(self) -> &'static [Mapping] {
        match self {
            Self::Codex => &[
                ("Stop", TurnEnd, "codex_turn_"),
                ("PermissionRequest", PermissionRequest, "codex_auth_"),
                ("SessionStart", SessionStart, ""),
                ("UserPromptSubmit", Running, ""),
                ("SubagentStop", SubagentStop, ""),
                ("Interrupt", Interrupt, ""),
                ("SessionEnd", SessionEnd, ""),
            ],
            Self::OpenCode => &[
                ("session.execution.succeeded", TurnEnd, "opencode_turn_"),
                ("permission.asked", PermissionRequest, "opencode_auth_"),
            ],
            Self::DeepSeekHarness => &[("Stop", TurnEnd, "dsh_turn_")],
        }
    }
    pub fn native(self, name: &str) -> Option<EventKind> {
        self.mappings().iter().find(|m| m.0 == name).map(|m| m.1)
    }
    pub fn unified(self, name: &str) -> Option<EventKind> {
        self.mappings()
            .iter()
            .find(|m| m.1.text().0 == name)
            .map(|m| m.1)
    }
    pub fn owns(self, kind: EventKind, id: &str) -> bool {
        self.mappings()
            .iter()
            .any(|m| m.1 == kind && !m.2.is_empty() && managed_id(id, m.2))
    }
    fn managed(self) -> impl Iterator<Item = Mapping> {
        self.mappings().iter().copied().filter(|m| !m.2.is_empty())
    }
    fn marker(self) -> String {
        format!(" agent-hook {} --managed ", self.key())
    }
}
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
pub fn remove_managed(agent: AgentId, doc: &mut Value) -> Result<usize, String> {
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
    let marker = agent.marker();
    let legacy = LEGACY_EVENTS
        .into_iter()
        .filter(|_| agent == AgentId::Codex)
        .map(|name| (name, ""));
    for (event, prefix) in agent
        .managed()
        .map(|(name, _, prefix)| (name, prefix))
        .chain(legacy)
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
                            .and_then(|s| s.rsplit_once(&marker))
                            .is_some_and(|(exe, id)| {
                                let quoted = (exe.starts_with('\'') && exe.ends_with('\''))
                                    || (exe.starts_with('"') && exe.ends_with('"'));
                                let id = if agent == AgentId::Codex {
                                    id.strip_prefix("--review ").unwrap_or(id)
                                } else {
                                    id
                                };
                                quoted && managed_id(id, prefix)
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
    agent: AgentId,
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
    let marker = agent.marker();
    for (event, id) in managed_rules(agent, rules, new_id)? {
        hooks.entry(event).or_insert_with(|| json!([])).as_array_mut().ok_or("事件必须是数组")?
            .push(json!({"hooks":[{"type":"command","command":format!("{executable}{marker}{id}"),"timeout":3}]}));
    }
    Ok(())
}
pub fn managed_rules(
    agent: AgentId,
    rules: &mut Value,
    new_id: impl Fn() -> String,
) -> Result<std::collections::BTreeMap<&'static str, String>, String> {
    let list = rules.as_array_mut().ok_or("触发器列表无效")?;
    let mut ids = std::collections::BTreeMap::new();
    for (event, kind, prefix) in agent.managed() {
        let message = kind.text().1;
        let id = if let Some(rule) = list
            .iter()
            .find(|r| r["type"] == 0 && r["id"].as_str().is_some_and(|id| managed_id(id, prefix)))
        {
            AgentEvent {
                agent,
                kind,
                project: agent.label(),
            }
            .fields(rule)
            .map_err(|_| format!("请检查 {} 的字段", rule["name"]))?;
            rule["id"].as_str().unwrap().to_owned()
        } else {
            let id = format!("{prefix}{}", new_id());
            let base = format!("{} · {message}", agent.label());
            let mut name = base.clone();
            let mut n = 2;
            while list.iter().any(|r| r["name"] == name) {
                name = format!("{base} ({n})");
                n += 1;
            }
            list.push(json!({"id":id,"name":name,"enabled":true,"type":0,"fx":[0],
                "fields":[["project","SNotice",true],["message",message,true]],
                "body":"{message}","cfg":{"title":format!("{} · {{project}}",agent.label())}}));
            id
        };
        ids.insert(event, id);
    }
    Ok(ids)
}

pub struct AgentEvent<'a> {
    pub agent: AgentId,
    pub kind: EventKind,
    project: &'a str,
}
impl<'a> AgentEvent<'a> {
    pub fn normalize(agent: AgentId, input: &'a Value) -> Result<Self, &'static str> {
        let kind = input["hook_event_name"]
            .as_str()
            .and_then(|name| agent.native(name))
            .ok_or("unsupported agent event")?;
        let project = input["cwd"]
            .as_str()
            .and_then(|cwd| std::path::Path::new(cwd).file_name())
            .and_then(|name| name.to_str())
            .unwrap_or(agent.label());
        Ok(Self {
            agent,
            kind,
            project,
        })
    }
    pub fn fields(&self, rule: &Value) -> Result<Value, &'static str> {
        let (event, message) = self.kind.text();
        // Never pass through tool arguments, prompts, transcript paths or model output.
        let mut body = json!({});
        for field in rule["fields"].as_array().ok_or("missing trigger fields")? {
            let key = field[0].as_str().ok_or("invalid trigger field")?;
            let value = match key {
                "agent" => self.agent.label(),
                "event" => event,
                "project" => self.project,
                "message" => message,
                _ => continue,
            };
            body[key] = json!(value);
        }
        crate::hooks::checked_fields(rule, Some(&body), &mut (0, 0))
            .map_err(|_| "incompatible trigger fields")?;
        Ok(body)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickTarget {
    None,
    Codex,
    Terminal(i32),
}

pub struct Policy {
    pub group: bool,
    pub quiet: bool,
    pub jump: bool,
    pub terminal_jump: bool,
}

impl Policy {
    pub fn target(&self, source_pid: Option<i32>) -> ClickTarget {
        if self.jump {
            ClickTarget::Codex
        } else if self.terminal_jump {
            source_pid
                .filter(|pid| *pid > 1)
                .map_or(ClickTarget::None, ClickTarget::Terminal)
        } else {
            ClickTarget::None
        }
    }

    pub fn new(
        agent: AgentId,
        kind: EventKind,
        desktop: crate::desktop::Desktop,
        config: &Value,
    ) -> Self {
        if agent != AgentId::Codex {
            return Self {
                group: false,
                quiet: false,
                jump: false,
                terminal_jump: desktop.terminal_jump() && config["terminalJump"] == true,
            };
        }
        let routine = kind != PermissionRequest;
        Self {
            group: routine && config["codexGroup"] == true,
            quiet: routine && desktop.codex_integration() && config["codexQuiet"] == true,
            terminal_jump: false,
            jump: desktop.codex_integration() && config["codexJump"] == true,
        }
    }
}

pub fn decorate(payloads: &mut [Value], count: u32, target: ClickTarget) {
    for payload in payloads {
        if payload["category"] == "" {
            match target {
                ClickTarget::Codex => payload["activateCodex"] = json!(true),
                ClickTarget::Terminal(pid) => payload["terminalSourcePid"] = json!(pid),
                ClickTarget::None => {}
            }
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
    fn codex(input: &Value, rule: &Value) -> Result<Value, &'static str> {
        AgentEvent::normalize(AgentId::Codex, input)?.fields(rule)
    }
    #[test]
    fn terminal_jump_is_source_scoped_and_native_only() {
        use crate::desktop::Desktop;
        let cfg = json!({"terminalJump":true,"codexJump":true});
        for agent in [AgentId::OpenCode, AgentId::DeepSeekHarness] {
            let policy = Policy::new(agent, TurnEnd, Desktop::MacOS, &cfg);
            assert_eq!(policy.target(Some(42)), ClickTarget::Terminal(42));
            assert_eq!(policy.target(None), ClickTarget::None);
            assert_eq!(policy.target(Some(-1)), ClickTarget::None);
            assert_eq!(
                Policy::new(agent, TurnEnd, Desktop::Windows, &cfg).target(Some(42)),
                ClickTarget::None
            );
            assert_eq!(
                Policy::new(
                    agent,
                    TurnEnd,
                    Desktop::MacOS,
                    &json!({"terminalJump":false})
                )
                .target(Some(42)),
                ClickTarget::None
            );
        }
        assert_eq!(
            Policy::new(AgentId::Codex, TurnEnd, Desktop::MacOS, &cfg).target(Some(42)),
            ClickTarget::Codex
        );
        let mut payloads =
            ["", "barrage", "flash_edge"].map(|category| json!({"category":category}));
        decorate(&mut payloads, 1, ClickTarget::Terminal(42));
        assert_eq!(payloads[0], json!({"category":"","terminalSourcePid":42}));
        assert!(
            payloads[1..]
                .iter()
                .all(|p| p.get("terminalSourcePid").is_none())
        );
    }

    #[test]
    fn source_specific_events() {
        for agent in AgentId::ALL {
            for &(native, kind, _) in agent.mappings() {
                let input =
                    json!({"hook_event_name":native,"cwd":"/private/demo","session_id":"secret"});
                let event = AgentEvent::normalize(agent, &input).unwrap();
                assert_eq!(agent.unified(kind.text().0), Some(event.kind));
                assert_eq!(event.fields(&json!({"fields":[["agent","",true],["project","",true],["event","",true]]})).unwrap(),json!({"agent":agent.label(),"project":"demo","event":kind.text().0}));
            }
        }
        assert_eq!(AgentId::DeepSeekHarness.native("PermissionRequest"), None);
        assert_eq!(AgentId::OpenCode.native("Stop"), None);
    }

    #[test]
    fn permission_prompts_bypass_quiet_and_grouping_but_allow_app_activation() {
        use crate::desktop::Desktop;
        let cfg = json!({"codexQuiet":true,"codexGroup":true,"codexJump":true});
        let normal = Policy::new(AgentId::Codex, TurnEnd, Desktop::MacOS, &cfg);
        assert!(normal.group && normal.quiet && normal.jump);
        let prompt = Policy::new(AgentId::Codex, PermissionRequest, Desktop::MacOS, &cfg);
        assert!(!prompt.group && !prompt.quiet && prompt.jump);
        let other = Policy::new(AgentId::Codex, TurnEnd, Desktop::Wayland, &cfg);
        assert!(other.group && !other.quiet && !other.jump);
        let off = Policy::new(AgentId::Codex, TurnEnd, Desktop::MacOS, &json!({}));
        assert!(!off.group && !off.quiet && !off.jump);
    }

    #[test]
    fn summary_decorates_text_but_only_native_notifications_activate_codex() {
        let mut payloads = ["", "barrage", "flash_edge"]
            .map(|category| json!({"category":category,"message":"完成"}));
        decorate(&mut payloads, 4, ClickTarget::Codex);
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
