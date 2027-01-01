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
}

use EventKind::*;

impl EventKind {
    pub fn text(self) -> (&'static str, &'static str) {
        match self {
            TurnEnd => ("turn_end", "本轮执行结束"),
            PermissionRequest => ("permission_request", "正在等待授权"),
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
    pub(super) fn mappings(self) -> &'static [Mapping] {
        match self {
            Self::Codex => &[
                ("Stop", TurnEnd, "codex_turn_"),
                ("PermissionRequest", PermissionRequest, "codex_auth_"),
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
}
pub struct AgentEvent<'a> {
    pub agent: AgentId,
    pub kind: EventKind,
    pub(super) project: &'a str,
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

#[cfg(test)]
mod tests {
    use super::*;
    fn codex(input: &Value, rule: &Value) -> Result<Value, &'static str> {
        AgentEvent::normalize(AgentId::Codex, input)?.fields(rule)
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
    fn maps_events_without_forwarding_private_fields() {
        let rule = json!({"fields":[["event","",true],["agent","",true],["tool_input","",false]]});
        for (name, event) in [
            ("PermissionRequest", "permission_request"),
            ("Stop", "turn_end"),
        ] {
            let input = json!({"hook_event_name":name,"tool_input":"private","last_assistant_message":"private"});
            assert_eq!(
                codex(&input, &rule).unwrap(),
                json!({"event":event,"agent":"Codex"})
            );
        }
        for unsupported in [
            "PreToolUse",
            "SessionStart",
            "UserPromptSubmit",
            "SubagentStop",
            "Interrupt",
            "SessionEnd",
        ] {
            assert!(codex(&json!({"hook_event_name":unsupported}), &rule).is_err());
        }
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
