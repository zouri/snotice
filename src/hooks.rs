//! User-defined notification routes shared by HTTP and device inputs.
use crate::notification;
use serde_json::{Value, json};
use std::collections::HashSet;
use tokio::sync::Semaphore;

pub fn path_id(path: &str) -> Option<&str> {
    path.strip_prefix("/api/hooks/").filter(|id| valid_id(id))
}
pub(crate) fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn typed(kind: &str, value: &Value) -> bool {
    match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        _ => false,
    }
}
fn parse(kind: &str, raw: &str) -> Result<Value, String> {
    if kind == "string" {
        return Ok(json!(raw));
    }
    serde_json::from_str(raw.trim())
        .ok()
        .filter(|v| typed(kind, v))
        .ok_or_else(|| format!("需要 {kind} 类型的值"))
}
fn template(text: &str, values: &Value) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((head, tail)) = rest.split_once('{') {
        out.push_str(head);
        let (key, next) = tail.split_once('}').ok_or("模板缺少右括号")?;
        let val = values
            .get(key)
            .ok_or_else(|| format!("未定义的字段：{key}"))?;
        if let Some(s) = val.as_str() {
            out.push_str(s)
        } else {
            out.push_str(&val.to_string())
        }
        if out.len() > 65536 {
            return Err("模板结果过长".into());
        }
        rest = next;
    }
    out.push_str(rest);
    if out.len() > 65536 {
        return Err("模板结果过长".into());
    }
    Ok(out.trim().into())
}

fn fields(rule: &Value, input: Option<&Value>) -> Result<Value, String> {
    let mut values = json!({});
    let fields = rule["fields"].as_array().ok_or("缺少字段列表")?;
    if fields.len() > 64 {
        return Err("最多 64 个字段".into());
    }
    for field in fields {
        let key = field[0].as_str().ok_or("缺少字段名")?;
        if !valid_id(key)
            || key.contains('-')
            || key.as_bytes()[0].is_ascii_digit()
            || values.get(key).is_some()
        {
            return Err(format!("无效或重复字段：{key}"));
        }
        let example = field[1].as_str().ok_or("示例值必须是文本")?;
        let required = field[2].as_bool().ok_or("缺少必填标记")?;
        let kind = field[3].as_str().unwrap_or("string");
        if !matches!(kind, "string" | "number" | "boolean") {
            return Err("未知字段类型".into());
        }
        let fallback = field[4].as_str().unwrap_or("");
        let default = if !required && !fallback.trim().is_empty() {
            parse(kind, fallback)?
        } else {
            json!("")
        };
        let value = if let Some(obj) = input {
            obj.get(key).cloned()
        } else if !example.trim().is_empty() {
            Some(parse(kind, example)?)
        } else {
            None
        };
        values[key] = match value {
            None if required => return Err(format!("缺少必填字段：{key}")),
            None => default,
            Some(v) if !typed(kind, &v) => return Err(format!("{key} 必须为 {kind}")),
            Some(v) if required && v.as_str().is_some_and(|s| s.trim().is_empty()) => {
                return Err(format!("{key} 不能为空"));
            }
            Some(v) => v,
        };
    }
    if let Some(input) = input {
        for k in input.as_object().ok_or("请求体必须是 JSON 对象")?.keys() {
            if values.get(k).is_none() {
                return Err(format!("未定义的字段：{k}"));
            }
        }
    }
    Ok(values)
}

fn render(rule: &Value, input: Option<&Value>, config: &Value) -> Result<Vec<Value>, String> {
    let values = fields(rule, input)?;
    let cfg = &rule["cfg"];
    let body = template(rule["body"].as_str().ok_or("缺少通知模板")?, &values)?;
    let fx = rule["fx"].as_array().ok_or("缺少通知效果")?;
    let title = if fx.iter().any(|v| v == 0) {
        template(cfg["title"].as_str().unwrap_or(""), &values)?
    } else {
        String::new()
    };
    let title = if title.is_empty() {
        rule["name"].as_str().ok_or("缺少名称")?
    } else {
        &title
    };
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for item in fx {
        let effect = item.as_u64().ok_or("无效通知效果")?;
        if !seen.insert(effect) {
            return Err("重复的通知效果".into());
        }
        let mut raw = json!({"title":title,"message":body});
        match effect {
            0 => {}
            1 => {
                raw["category"] = json!("flash_edge");
                raw["flashColor"] = cfg["edge"].clone();
                raw["edgeWidth"] = cfg["width"].clone();
                raw["edgeStyle"] = cfg["edgeStyle"].clone();
                if let Some(opacity) = cfg["edgeOpacity"].as_f64() {
                    raw["edgeOpacity"] = json!(opacity / 100.);
                }
                raw["flashDuration"] = json!(cfg["edgeTime"].as_u64().unwrap_or(2) * 1000);
                raw["edgeRepeat"] = json!(1);
            }
            2 => {
                raw["category"] = json!("flash_full");
                raw["flashColor"] = cfg["fill"].clone();
                raw["flashDuration"] = json!(cfg["fillTime"].as_u64().unwrap_or(2) * 1000);
            }
            3 => {
                raw["category"] = json!("barrage");
                if let Some(line) = cfg["line"].as_str().filter(|s| !s.trim().is_empty()) {
                    raw["message"] = json!(template(line, &values)?);
                }
                if raw["message"] == "" {
                    return Err("弹幕不能为空".into());
                }
                raw["barrageColor"] = cfg["ink"].clone();
                raw["barrageFontSize"] = cfg["size"].clone();
                raw["barrageDuration"] = json!(cfg["speed"].as_u64().unwrap_or(6) * 1000);
            }
            4 => {
                if config["showSound"] != false {
                    results.push(json!({"category":"sound","title":title,"message":"","showSound":true,
                        "soundVolume":cfg["volume"].as_f64().unwrap_or(20.)/100.,
                        "soundName":match cfg["tone"].as_u64(){Some(440)=>"Pop",Some(880)=>"Ping",_=>"Glass"}}));
                }
                continue;
            }
            _ => return Err("未知通知效果".into()),
        }
        let mut payload = notification::normalize(&raw, config).map_err(|e| e.join(" "))?;
        payload["showSound"] = json!(false);
        match effect {
            0 => payload["dismissSeconds"] = json!(cfg["seconds"].as_u64().unwrap_or(4)),
            2 => payload["fillOpacity"] = json!(cfg["opacity"].as_f64().unwrap_or(16.) / 100.),
            3 => {
                if let Some(opacity) = cfg["inkOpacity"].as_f64() {
                    payload["barrageOpacity"] = json!(opacity / 100.);
                }
                payload["laneFraction"] = json!(cfg["lane"].as_f64().unwrap_or(22.) / 100.);
                payload["barrageLane"] = json!("top");
                payload["travelSeconds"] = json!(cfg["speed"].as_u64().unwrap_or(6));
            }
            _ => {}
        }
        if matches!(effect, 1 | 2) && config["showFlash"] == false
            || effect == 3 && config["showBarrage"] == false
        {
            continue;
        }
        results.push(payload);
    }
    if fx.is_empty() {
        return Err("请选择通知效果".into());
    }
    Ok(results)
}
pub fn validate(list: &Value) -> Result<(), String> {
    let rules = list.as_array().ok_or("触发器必须为数组")?;
    if rules.len() > 256 || list.to_string().len() > 1048576 {
        return Err("触发器配置过大".into());
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut shortcuts = HashSet::new();
    for rule in rules {
        let id = rule["id"].as_str().unwrap_or("");
        let name = rule["name"].as_str().unwrap_or("").trim();
        if !valid_id(id)
            || !ids.insert(id)
            || name.is_empty()
            || !names.insert(name)
            || !rule["enabled"].is_boolean()
        {
            return Err("触发器名称、编号或开关无效或重复".into());
        }
        match rule["type"].as_u64() {
            Some(0) => {}
            Some(3) => {
                let tag = crate::hotkeys::tag(rule).ok_or("请选择有效的快捷键")?;
                if rule["fields"] != json!([]) {
                    return Err("快捷键触发器不接受输入参数".into());
                }
                if rule["enabled"] == true && !shortcuts.insert(tag) {
                    return Err("快捷键已被其他触发器使用".into());
                }
            }
            Some(1) if rule["groupId"].as_str().is_some_and(valid_id) => {}
            Some(2)
                if (rule["builtin"] == true || rule["remoteId"].as_str().is_some_and(valid_id))
                    && rule["rule"].as_str().is_some_and(|s| {
                        !s.is_empty() && s.len() <= 1024 && rumqttc::valid_filter(s)
                    }) => {}
            _ => return Err("触发来源无效".into()),
        }
        let cfg = &rule["cfg"];
        if !cfg["edgeStyle"].is_null()
            && !crate::prefs::STYLES.contains(&cfg["edgeStyle"].as_str().unwrap_or(""))
        {
            return Err("边缘样式无效".into());
        }
        for (k, min, max) in [
            ("edgeOpacity", 10, 100),
            ("inkOpacity", 10, 100),
            ("seconds", 1, 10),
            ("width", 2, 28),
            ("edgeTime", 1, 8),
            ("opacity", 5, 35),
            ("fillTime", 1, 6),
            ("size", 16, 60),
            ("speed", 3, 15),
            ("lane", 10, 85),
            ("volume", 0, 100),
        ] {
            if !cfg[k].is_null() && !cfg[k].as_u64().is_some_and(|n| (min..=max).contains(&n)) {
                return Err(format!("参数越界：{k}"));
            }
        }
        for key in ["edge", "ink", "fill"] {
            if !cfg[key].is_null()
                && !cfg[key].as_str().is_some_and(|s| {
                    s.starts_with('#')
                        && s.len() == 7
                        && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
                })
            {
                return Err("颜色格式无效".into());
            }
        }
        render(rule, None, &notification::config(0))?;
    }
    Ok(())
}

pub async fn fire(
    rule: &Value,
    input: &Value,
    config: &Value,
    pending: &Semaphore,
) -> (u16, Value) {
    let fail = |code, msg: &str| (code, json!({"success":false,"error":msg}));
    if rule["enabled"] != true || config["showNotifications"] == false {
        return fail(409, "触发器已暂停");
    }
    let payloads = match render(rule, Some(input), config) {
        Ok(p) if p.is_empty() => return fail(403, "通知通道已关闭"),
        Ok(p) => p,
        Err(e) => return fail(400, &e),
    };
    let Ok(_permit) = pending.try_acquire() else {
        return fail(503, "待处理通知过多");
    };
    let code = send_all(payloads).await;
    if code != 200 {
        return fail(code, "通知投递失败");
    }
    (200, json!({"success":true,"id":rule["id"]}))
}

async fn send_all(payloads: Vec<Value>) -> u16 {
    // A pending system permission prompt must not hold up the other effects.
    let mut tasks = tokio::task::JoinSet::new();
    for payload in payloads {
        tasks.spawn(notification::send(payload));
    }
    let mut code = 200;
    while let Some(result) = tasks.join_next().await {
        code = match result {
            Ok(200) => code,
            Ok(403) => 403,
            _ => 500,
        };
    }
    code
}

pub fn sample(mut rule: Value) -> Result<(), String> {
    rule["id"] = json!("preview");
    rule["type"] = json!(0);
    validate(&json!([rule]))?;
    let payloads = render(&rule, None, &crate::prefs::current())?;
    if payloads.is_empty() {
        return Err("通知通道已关闭".into());
    }
    let permit = crate::triggers::PENDING
        .try_acquire()
        .map_err(|_| "待处理通知过多")?;
    crate::triggers::runtime()?.spawn(async move {
        let _permit = permit;
        send_all(payloads).await;
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rule() -> Value {
        json!({"id":"build","name":"构建","type":0,"enabled":true,
        "fields":[["project","App",true],["count","3",false,"number","0"],["ok","true",false,"boolean","false"]],
        "fx":[0,1,2,3,4],"body":"{project}: {count} / {ok}","cfg":{"line":"{project}","edgeTime":3}})
    }
    #[test]
    fn templates_are_typed_and_single_pass() {
        let rule = rule();
        validate(&json!([rule])).unwrap();
        let config = notification::config(0);
        let out = render(&rule, Some(&json!({"project":"{ok}"})), &config).unwrap();
        assert_eq!(out.len(), 5);
        assert_eq!(out[0]["message"], "{ok}: 0 / false");
        assert_eq!(out[1]["flashDuration"], 3000);
        assert_eq!(out[3]["message"], "{ok}");
        assert_eq!(out[4]["category"], "sound");
        for bad in [
            json!({}),
            json!({"project":"X","count":"1"}),
            json!({"project":"X","unexpected":1}),
        ] {
            assert!(render(&rule, Some(&bad), &config).is_err())
        }
    }
    #[test]
    fn local_effects_respect_global_channels_and_screen() {
        let mut r = rule();
        r["cfg"]["edgeStyle"] = json!("rainbow");
        r["cfg"]["edgeOpacity"] = json!(60);
        r["cfg"]["inkOpacity"] = json!(75);
        let mut config = notification::config(0);
        config["display"] = json!("cursor");
        let out = render(&r, None, &config).unwrap();
        assert_eq!(out[1]["edgeStyle"], "rainbow");
        assert_eq!(out[1]["edgeOpacity"], 0.6);
        assert_eq!(out[3]["barrageOpacity"], 0.75);
        assert!(out[1..4].iter().all(|p| p["display"] == "cursor"));
        for key in ["showFlash", "showSound", "showBarrage"] {
            config[key] = json!(false);
        }
        assert_eq!(render(&r, None, &config).unwrap().len(), 1);
        r["cfg"]["edgeStyle"] = json!("invalid");
        assert!(validate(&json!([r])).is_err());
    }
    #[test]
    fn inactive_title_does_not_require_removed_fields() {
        let mut r = rule();
        r["cfg"]["title"] = json!("{removed}");
        r["fx"] = json!([3]);
        validate(&json!([r])).unwrap();
        r["fx"] = json!([0, 3]);
        assert!(validate(&json!([r])).is_err());
    }
    #[test]
    fn invalid_configs_are_rejected() {
        let mut r = rule();
        assert!(validate(&json!([r, r])).is_err());
        r["body"] = json!("{missing}");
        assert!(validate(&json!([r])).is_err());
        assert!(path_id("/api/hooks/../x").is_none());
    }
}
