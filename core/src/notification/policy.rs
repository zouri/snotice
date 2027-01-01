use serde_json::{Value, json};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickTarget {
    None,
    Codex,
    Terminal { pid: i32, precise: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Immediate,
    Routine { group: bool, quiet: bool },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub delivery: Delivery,
    pub target: ClickTarget,
}
impl Policy {
    pub fn group(self) -> bool {
        matches!(self.delivery, Delivery::Routine { group: true, .. })
    }
    pub fn quiet(self) -> bool {
        matches!(self.delivery, Delivery::Routine { quiet: true, .. })
    }
}
pub fn decorate(payloads: &mut [Value], count: u32, target: ClickTarget) {
    for payload in payloads {
        if payload["category"] == "" {
            match target {
                ClickTarget::Codex => payload["activateCodex"] = json!(true),
                ClickTarget::Terminal { pid, precise } => {
                    payload["terminalSourcePid"] = json!(pid);
                    payload["terminalPreciseJump"] = json!(precise);
                }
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
}
