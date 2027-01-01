use super::{AgentEvent, AgentId, EventKind};
use serde_json::{Value, json};
impl AgentId {
    pub fn managed_kind(self, id: &str) -> Option<EventKind> {
        self.mappings()
            .iter()
            .find(|m| managed_id(id, m.2))
            .map(|m| m.1)
    }
    pub fn matches_rule(self, kind: EventKind, id: &str, rules: &Value) -> bool {
        self.managed_kind(id) == Some(kind)
            && rules.as_array().is_some_and(|list| {
                list.iter()
                    .filter(|r| {
                        r["type"] == 0
                            && r["id"].as_str().and_then(|i| self.managed_kind(i)) == Some(kind)
                    })
                    .all(|r| r["id"] == id)
            })
    }
    pub fn matches_rules(self, ids: &Value, rules: &Value) -> bool {
        ids.as_object().is_some_and(|map| {
            map.len() == self.mappings().len()
                && self.mappings().iter().all(|&(name, kind, _)| {
                    ids[name]
                        .as_str()
                        .is_some_and(|id| self.matches_rule(kind, id, rules))
                })
        })
    }
    fn marker(self) -> String {
        format!(" agent-hook {} --managed ", self.key())
    }
}

fn managed_id(id: &str, prefix: &str) -> bool {
    id.strip_prefix(prefix)
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[derive(PartialEq, Eq)]
pub enum Ownership {
    Absent,
    Managed,
    Conflict,
}

fn handler(command: &str) -> Value {
    json!({"type":"command","command":command,"timeout":3})
}

// Match the entire generated handler. Sibling commands belong to the user.
pub fn remove_managed(
    agent: AgentId,
    doc: &mut Value,
    valid_command: impl Fn(&str, EventKind, &str) -> bool,
) -> Result<Ownership, String> {
    let root = doc.as_object_mut().ok_or("hooks.json 顶层必须是对象")?;
    let Some(hooks) = root.get_mut("hooks") else {
        return Ok(Ownership::Absent);
    };
    let hooks = hooks
        .as_object_mut()
        .ok_or("hooks.json 的 hooks 必须是对象")?;
    let marker = agent.marker();
    let mut found = Ownership::Absent;
    for &(event, kind, prefix) in agent.mappings() {
        let Some(groups) = hooks.get_mut(event) else {
            continue;
        };
        let groups = groups
            .as_array_mut()
            .ok_or_else(|| format!("{event} 必须是数组"))?;
        let mut removed = false;
        for group in groups.iter_mut() {
            let plain = group.as_object().is_some_and(|obj| obj.len() == 1);
            let handlers = group
                .get_mut("hooks")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| format!("{event} 的 hooks 必须是数组"))?;
            let mut index = None;
            for (i, h) in handlers.iter().enumerate() {
                let Some(command) = h["command"].as_str() else {
                    continue;
                };
                let Some((exe, id)) = command.rsplit_once(&marker) else {
                    continue;
                };
                if !plain
                    || removed
                    || index.is_some()
                    || !managed_id(id, prefix)
                    || !valid_command(exe, kind, id)
                    || *h != handler(command)
                {
                    return Ok(Ownership::Conflict);
                }
                index = Some(i);
            }
            if let Some(i) = index {
                handlers.remove(i);
                removed = true;
                if handlers.is_empty() {
                    *group = Value::Null;
                }
            }
        }
        if removed {
            found = Ownership::Managed;
            groups.retain(|g| !g.is_null());
            if groups.is_empty() {
                hooks.remove(event);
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
        hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or("事件必须是数组")?
            .push(json!({"hooks":[handler(&format!("{executable}{marker}{id}"))]}));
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
    for &(event, kind, prefix) in agent.mappings() {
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
