use super::{AgentId, EventKind};
use crate::{
    desktop::Desktop,
    notification::policy::{ClickTarget, Delivery, Policy},
};
use serde_json::Value;

pub fn delivery_policy(
    agent: AgentId,
    kind: EventKind,
    desktop: Desktop,
    config: &Value,
    source_pid: Option<i32>,
) -> Policy {
    let codex = agent == AgentId::Codex;
    let target = if codex && desktop.codex_integration() && config["codexJump"] == true {
        ClickTarget::Codex
    } else if !codex
        && desktop.terminal_jump()
        && config["terminalJump"] == true
        && let Some(pid) = source_pid.filter(|pid| *pid > 1)
    {
        ClickTarget::Terminal {
            pid,
            precise: config["terminalPreciseJump"] == true,
        }
    } else {
        ClickTarget::None
    };
    let delivery = match kind {
        EventKind::PermissionRequest => Delivery::Immediate,
        EventKind::TurnEnd => Delivery::Routine {
            group: codex && config["codexGroup"] == true,
            quiet: codex && desktop.codex_integration() && config["codexQuiet"] == true,
        },
    };
    Policy { delivery, target }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification::policy::decorate;
    use EventKind::*;
    use serde_json::json;

    #[test]
    fn unsupported_desktops_do_not_inherit_click_or_quiet_actions() {
        let config = json!({
            "codexGroup":true,"codexQuiet":true,"codexJump":true,
            "terminalJump":true,"terminalPreciseJump":true
        });
        for desktop in [
            Desktop::Windows,
            Desktop::X11,
            Desktop::Wayland,
            Desktop::Headless,
        ] {
            for agent in AgentId::ALL {
                for &(_, kind, _) in agent.mappings() {
                    let policy = delivery_policy(agent, kind, desktop, &config, Some(42));
                    assert_eq!(policy.target, ClickTarget::None);
                    assert!(!policy.quiet());
                    assert_eq!(policy.group(), agent == AgentId::Codex && kind == TurnEnd);
                }
            }
        }
    }

    #[test]
    fn terminal_precision_requires_explicit_opt_in() {
        let mut cfg = json!({"terminalJump":true,"codexJump":true});
        for agent in [AgentId::OpenCode, AgentId::DeepSeekHarness] {
            let target =
                |cfg: &Value, pid| delivery_policy(agent, TurnEnd, Desktop::MacOS, cfg, pid).target;
            assert_eq!(target(&cfg, None), ClickTarget::None);
            assert_eq!(target(&cfg, Some(-1)), ClickTarget::None);
            assert_eq!(
                target(&cfg, Some(42)),
                ClickTarget::Terminal {
                    pid: 42,
                    precise: false
                }
            );
            cfg["terminalPreciseJump"] = json!(true);
            assert_eq!(
                delivery_policy(agent, TurnEnd, Desktop::Windows, &cfg, Some(42)).target,
                ClickTarget::None
            );
            let mut payloads =
                ["", "barrage", "flash_edge"].map(|category| json!({"category":category}));
            decorate(&mut payloads, 1, target(&cfg, Some(42)));
            assert_eq!(
                payloads[0],
                json!({"category":"","terminalSourcePid":42,"terminalPreciseJump":true})
            );
            assert!(
                payloads[1..]
                    .iter()
                    .all(|p| p.get("terminalSourcePid").is_none())
            );
            assert_eq!(
                target(&json!({"terminalPreciseJump":true}), Some(42)),
                ClickTarget::None
            );
            cfg["terminalPreciseJump"] = json!(false);
        }
    }
    #[test]
    fn immediate_events_bypass_suppression_not_click_policy() {
        let cfg = json!({"codexQuiet":true,"codexGroup":true,"codexJump":true});
        let policy = |kind, desktop| delivery_policy(AgentId::Codex, kind, desktop, &cfg, None);
        let normal = policy(TurnEnd, Desktop::MacOS);
        assert!(normal.group() && normal.quiet());
        let prompt = policy(PermissionRequest, Desktop::MacOS);
        assert!(!prompt.group() && !prompt.quiet());
        assert_eq!(prompt.target, ClickTarget::Codex);
        let other = policy(TurnEnd, Desktop::Wayland);
        assert!(other.group() && !other.quiet());
        assert_eq!(other.target, ClickTarget::None);
    }
}
