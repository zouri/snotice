//! OpenCode owns the plugin directory. Only touch an exact generated file.
use super::{AgentId, Ownership, Value};
const TEMPLATE: &str = include_str!("../opencode.js");

pub(super) fn render(settings: &Value) -> Vec<u8> {
    format!("const snotice = {settings};\n{TEMPLATE}").into_bytes()
}

pub(super) fn inspect(bytes: &[u8], rules: &Value, valid_path: impl Fn(&str) -> bool) -> Ownership {
    let settings = std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.lines().next())
        .and_then(|s| s.strip_prefix("const snotice = ")?.strip_suffix(';'))
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    if settings.is_some_and(|s| {
        s.as_object().is_some_and(|obj| obj.len() == 2)
            && AgentId::OpenCode.matches_rules(&s["rules"], rules)
            && render(&s) == bytes
            && s["exe"].as_str().is_some_and(valid_path)
    }) {
        Ownership::Managed
    } else {
        Ownership::Conflict
    }
}
