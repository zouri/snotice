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
pub(crate) fn template(text: &str, values: &Value) -> Result<String, String> {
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
    checked_fields(rule, input, &mut (0, 0))
}

pub(crate) fn checked_fields(
    rule: &Value,
    input: Option<&Value>,
    field_at: &mut (usize, usize),
) -> Result<Value, String> {
    let mut values = json!({});
    let fields = rule["fields"].as_array().ok_or("缺少字段列表")?;
    if fields.len() > 64 {
        return Err("最多 64 个字段".into());
    }
    for (index, field) in fields.iter().enumerate() {
        *field_at = (index, 0);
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
            field_at.1 = 4;
            parse(kind, fallback)?
        } else {
            json!("")
        };
        field_at.1 = 1;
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

pub const ANIMATIONS: [(&str, &str); 4] = [
    ("builtin:speed", "赤焰超跑"),
    ("builtin:dragon", "水晶飞龙"),
    ("builtin:royal", "皇冠宝箱"),
    ("builtin:portal", "星旋召唤门"),
];
pub const ANIMATION_POSITIONS: [(&str, &str); 5] = [
    ("bottomCenter", "底部居中"),
    ("bottomLeft", "左下角"),
    ("bottomRight", "右下角"),
    ("center", "屏幕居中"),
    ("custom", "自定义"),
];
pub const DEFAULT_ANIMATION_SIZE: u64 = 42;

fn valid_animation(id: &str) -> bool {
    ANIMATIONS.iter().any(|(key, _)| id == *key)
        || id.strip_prefix("custom:").is_some_and(|file| {
            file.len() <= 1024
                && !file.starts_with('.')
                && !file.contains(['/', '\0'])
                && file.to_ascii_lowercase().ends_with(".mov")
        })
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
                if raw["message"].as_str().unwrap_or("").trim().is_empty() {
                    return Err("弹幕不能为空".into());
                }
                raw["barrageColor"] = cfg["ink"].clone();
                raw["barrageFontSize"] = cfg["size"].clone();
                let duration = cfg["barrageTime"].as_u64().or(cfg["speed"].as_u64());
                raw["barrageDuration"] = json!(duration.unwrap_or(6) * 1000);
            }
            4 => {
                if config["showSound"] != false {
                    let tone = match cfg["tone"].as_str() {
                        Some(id) => {
                            let (_, file) = id
                                .split_once(':')
                                .filter(|(kind, file)| {
                                    matches!(*kind, "system" | "custom")
                                        && !file.is_empty()
                                        && !file.starts_with('.')
                                        && !file.contains(['/', '\0'])
                                })
                                .ok_or("提示音文件名无效")?;
                            if file.len() > 1024 {
                                return Err("提示音文件名过长".into());
                            }
                            id
                        }
                        None => match cfg["tone"].as_u64() {
                            Some(440) => "Pop",
                            Some(880) => "Ping",
                            _ => "Glass",
                        },
                    };
                    results.push(
                        json!({"category":"sound","title":title,"message":"","showSound":true,
                        "soundVolume":cfg["volume"].as_f64().unwrap_or(20.)/100.,
                        "soundName":tone}),
                    );
                }
                continue;
            }
            5 => {
                let asset = cfg["animation"]
                    .as_str()
                    .filter(|s| valid_animation(s))
                    .ok_or("请选择有效的动画特效")?;
                if config["showAnimation"] != false {
                    results.push(json!({
                        "category":"animation", "title":title, "message":"", "showSound":false,
                        "animation":asset, "display":config["display"],
                        "animationPosition":cfg["animationPosition"].as_str().unwrap_or(ANIMATION_POSITIONS[0].0),
                        "animationX":cfg["animationX"].as_u64().unwrap_or(50),
                        "animationY":cfg["animationY"].as_u64().unwrap_or(50),
                        "animationSize":cfg["animationSize"].as_u64().unwrap_or(DEFAULT_ANIMATION_SIZE),
                        "animationOpacity":cfg["animationOpacity"].as_u64().unwrap_or(100),
                        "animationRepeat":cfg["animationRepeat"].as_u64().unwrap_or(1),
                        "animationInterval":cfg["animationInterval"].as_f64().unwrap_or(0.0),
                        "animationSpeed":cfg["animationSpeed"].as_u64().unwrap_or(100)
                    }));
                }
                continue;
            }
            _ => return Err("未知通知效果".into()),
        }
        let mut payload = notification::normalize(&raw, config).map_err(|e| e.join(" "))?;
        payload["showSound"] = json!(false);
        match effect {
            0 => payload["dismissSeconds"] = json!(cfg["seconds"].as_u64().unwrap_or(4)),
            1 => {
                if !cfg["edgeSpeed"].is_null() {
                    payload["edgeSpeed"] = cfg["edgeSpeed"].clone();
                }
                payload["edgeTrail"] = json!(cfg["edgeTrail"].as_u64().unwrap_or(20));
            }
            2 => {
                payload["fillOpacity"] = json!(cfg["opacity"].as_f64().unwrap_or(16.) / 100.);
                payload["fillFrequency"] = json!(cfg["fillFrequency"].as_f64().unwrap_or(1.5));
            }
            3 => {
                if let Some(opacity) = cfg["inkOpacity"].as_f64() {
                    payload["barrageOpacity"] = json!(opacity / 100.);
                }
                payload["barrageBackground"] = cfg["barrageBackground"].clone();
                payload["fontFamily"] = cfg["fontFamily"].clone();
                payload["fontWeight"] = cfg["fontWeight"].clone();
                payload["strokeColor"] = json!(cfg["strokeColor"].as_str().unwrap_or("#000000"));
                payload["strokeWidth"] = json!(cfg["strokeWidth"].as_f64().unwrap_or(1.5));
                payload["backgroundOpacity"] =
                    json!(cfg["backgroundOpacity"].as_f64().unwrap_or(93.) / 100.);
                payload["laneFraction"] = json!(cfg["lane"].as_f64().unwrap_or(22.) / 100.);
                payload["barrageLane"] = json!("top");
                let travel = match cfg["scrollSpeed"].as_u64() {
                    Some(percent) => 600.0 / percent as f64,
                    None => cfg["speed"].as_f64().unwrap_or(6.0),
                };
                payload["travelSeconds"] = json!(travel);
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
        if !cfg["fontFamily"].is_null()
            && !cfg["fontFamily"]
                .as_str()
                .is_some_and(|name| name.len() <= 256 && !name.chars().any(char::is_control))
        {
            return Err("弹幕字体无效".into());
        }
        if !cfg["fontWeight"].is_null()
            && !matches!(
                cfg["fontWeight"].as_str(),
                Some("ultraLight" | "light" | "regular" | "medium" | "semibold" | "bold" | "black")
            )
        {
            return Err("弹幕字重无效".into());
        }
        for (key, bounds) in [
            ("fillFrequency", 0.5..=2.5),
            ("strokeWidth", 0.0..=4.0),
            ("animationInterval", 0.0..=10.0),
        ] {
            if !cfg[key].is_null() && !cfg[key].as_f64().is_some_and(|n| bounds.contains(&n)) {
                return Err(format!("参数越界：{key}"));
            }
        }
        if !cfg["edgeStyle"].is_null()
            && !crate::prefs::STYLES.contains(&cfg["edgeStyle"].as_str().unwrap_or(""))
        {
            return Err("边缘样式无效".into());
        }
        if !cfg["animationPosition"].is_null()
            && !ANIMATION_POSITIONS
                .iter()
                .any(|(id, _)| cfg["animationPosition"] == *id)
        {
            return Err("动画播放位置无效".into());
        }
        for (k, min, max) in [
            ("animationX", 0, 100),
            ("animationY", 0, 100),
            ("animationSize", 10, 100),
            ("animationOpacity", 0, 100),
            ("animationRepeat", 1, 10),
            ("animationSpeed", 50, 200),
            ("edgeOpacity", 10, 100),
            ("inkOpacity", 10, 100),
            ("backgroundOpacity", 0, 100),
            ("seconds", 1, 10),
            ("width", 2, 28),
            ("edgeSpeed", 25, 400),
            ("edgeTrail", 5, 50),
            ("edgeTime", 1, 8),
            ("opacity", 5, 35),
            ("fillTime", 1, 6),
            ("size", 16, 60),
            ("speed", 3, 15),
            ("scrollSpeed", 25, 300),
            ("barrageTime", 1, 30),
            ("lane", 10, 85),
            ("volume", 0, 100),
        ] {
            if !cfg[k].is_null() && !cfg[k].as_u64().is_some_and(|n| (min..=max).contains(&n)) {
                return Err(format!("参数越界：{k}"));
            }
        }
        for key in ["edge", "ink", "fill", "barrageBackground", "strokeColor"] {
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
    let mut payloads = render(&rule, None, &crate::prefs::current())?;
    for payload in &mut payloads {
        if payload["category"] == "sound" {
            payload["soundPreview"] = json!(true);
        }
    }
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
    fn animations_use_local_assets_and_respect_channels() {
        let mut r = rule();
        r["fx"] = json!([3, 5]);
        let mut config = notification::config(0);
        config["display"] = json!("cursor");
        for asset in ANIMATIONS.iter().map(|p| p.0).chain(["custom:庆祝 2.MOV"]) {
            r["cfg"]["animation"] = json!(asset);
            validate(&json!([r])).unwrap();
            let out = render(&r, None, &config).unwrap();
            assert_eq!(out[0]["category"], "barrage");
            assert_eq!(out[1]["category"], "animation");
            assert_eq!(out[1]["display"], "cursor");
            assert_eq!(out[1]["animation"], asset);
            assert_eq!(out[1]["animationPosition"], "bottomCenter");
            assert_eq!(out[1]["animationSize"], 42);
            assert_eq!(out[1]["animationOpacity"], 100);
            assert_eq!(out[1]["animationRepeat"], 1);
            assert_eq!(out[1]["animationInterval"], 0.0);
            assert_eq!(out[1]["animationSpeed"], 100);
            assert_eq!(out[1]["showSound"], false);
        }
        config["showAnimation"] = json!(false);
        assert_eq!(render(&r, None, &config).unwrap().len(), 1);
        r["fx"] = json!([5]);
        assert!(render(&r, None, &config).unwrap().is_empty());
        for bad in [
            "",
            "builtin:missing",
            "custom:",
            "custom:../x.mov",
            "custom:/x.mov",
            "custom:.x.mov",
            "custom:x.mp4",
            "custom:x\0.mov",
            "https://example.org/x.mov",
        ] {
            r["cfg"]["animation"] = json!(bad);
            assert!(validate(&json!([r])).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn animation_interval_is_in_seconds_and_independent_of_speed() {
        let mut r = rule();
        r["fx"] = json!([5]);
        r["cfg"] = json!({"animation":"builtin:dragon","animationRepeat":3,"animationSpeed":200});
        let config = notification::config(0);
        let input = json!({"project":"App"});
        for seconds in [0.0, 0.1, 1.5, 10.0] {
            r["cfg"]["animationInterval"] = json!(seconds);
            validate(&json!([r])).unwrap();
            for event in [None, Some(&input)] {
                let out = render(&r, event, &config).unwrap();
                assert_eq!(out[0]["animationInterval"], seconds);
            }
        }
        for invalid in [json!(-0.1), json!(10.1), json!("1"), json!(false)] {
            r["cfg"]["animationInterval"] = invalid;
            assert!(validate(&json!([r])).is_err());
        }
    }
    #[test]
    fn animation_playback_limits_and_preview_match_delivery() {
        let mut r = rule();
        r["fx"] = json!([5]);
        r["cfg"]["animation"] = json!("custom:庆祝.mov");
        let config = notification::config(0);
        let input = json!({"project":"App"});
        for (count, speed, opacity) in [(1, 50, 0), (3, 125, 65), (10, 200, 100)] {
            r["cfg"]["animationRepeat"] = json!(count);
            r["cfg"]["animationSpeed"] = json!(speed);
            r["cfg"]["animationOpacity"] = json!(opacity);
            validate(&json!([r])).unwrap();
            for event in [None, Some(&input)] {
                let out = render(&r, event, &config).unwrap();
                assert_eq!(out.len(), 1);
                assert_eq!(out[0]["animationRepeat"], count);
                assert_eq!(out[0]["animationSpeed"], speed);
                assert_eq!(out[0]["animationOpacity"], opacity);
            }
        }
        for (key, low, high) in [
            ("animationRepeat", 0, 11),
            ("animationSpeed", 49, 201),
            ("animationOpacity", -1, 101),
        ] {
            for invalid in [json!(low), json!(high), json!(1.5), json!("100")] {
                let mut bad = r.clone();
                bad["cfg"][key] = invalid;
                assert!(validate(&json!([bad])).is_err());
            }
        }
    }
    #[test]
    fn custom_animation_coordinates_match_preview_and_delivery() {
        let mut r = rule();
        r["fx"] = json!([5]);
        r["cfg"] = json!({"animation":"builtin:speed", "animationPosition":"custom"});
        let config = notification::config(0);
        let input = json!({"project":"App"});
        let defaults = render(&r, None, &config).unwrap();
        assert_eq!(defaults[0]["animationX"], 50);
        assert_eq!(defaults[0]["animationY"], 50);
        for (x, y) in [(0, 100), (100, 0), (23, 67)] {
            r["cfg"]["animationX"] = json!(x);
            r["cfg"]["animationY"] = json!(y);
            validate(&json!([r])).unwrap();
            for event in [None, Some(&input)] {
                let out = render(&r, event, &config).unwrap();
                assert_eq!(out[0]["animationX"], x);
                assert_eq!(out[0]["animationY"], y);
            }
        }
        for key in ["animationX", "animationY"] {
            for invalid in [json!(-1), json!(101), json!(1.5), json!("50")] {
                let mut bad = r.clone();
                bad["cfg"][key] = invalid;
                assert!(validate(&json!([bad])).is_err());
            }
        }
    }
    #[test]
    fn animation_layout_is_validated_and_shared_by_preview_and_delivery() {
        let mut r = rule();
        r["fx"] = json!([5]);
        r["cfg"]["animation"] = json!("custom:测试.mov");
        let config = notification::config(0);
        let input = json!({"project":"App"});
        for (position, _) in ANIMATION_POSITIONS {
            r["cfg"]["animationPosition"] = json!(position);
            for size in [10, 35, 100] {
                r["cfg"]["animationSize"] = json!(size);
                validate(&json!([r])).unwrap();
                for event in [None, Some(&input)] {
                    let out = render(&r, event, &config).unwrap();
                    assert_eq!(out[0]["animationPosition"], position);
                    assert_eq!(out[0]["animationSize"], size);
                }
            }
        }
        for size in [json!(9), json!(101), json!(12.5), json!("40")] {
            r["cfg"]["animationSize"] = size;
            assert!(validate(&json!([r])).is_err());
        }
        r["cfg"]["animationSize"] = json!(42);
        r["cfg"]["animationPosition"] = json!("top");
        assert!(validate(&json!([r])).is_err());
    }
    #[test]
    fn sound_library_and_legacy_tones() {
        let mut r = rule();
        r["fx"] = json!([4]);
        r["cfg"]["volume"] = json!(35);
        let config = notification::config(0);
        for (tone, expected) in [
            (json!(440), "Pop"),
            (json!(660), "Glass"),
            (json!(880), "Ping"),
            (json!("system:Basso.aiff"), "system:Basso.aiff"),
            (json!("custom:完成 2.wav"), "custom:完成 2.wav"),
        ] {
            r["cfg"]["tone"] = tone;
            validate(&json!([r])).unwrap();
            let out = render(&r, None, &config).unwrap();
            assert_eq!(out[0]["soundName"], expected);
            assert_eq!(out[0]["soundVolume"], 0.35);
        }
        for invalid in [
            "custom:",
            "custom:../file.wav",
            "system:/tmp/sound",
            "file:name",
        ] {
            r["cfg"]["tone"] = json!(invalid);
            assert!(validate(&json!([r])).is_err());
        }
    }
    #[test]
    fn barrage_font_settings() {
        let mut r = rule();
        let config = notification::config(0);
        r["cfg"]["fontFamily"] = json!("Songti SC");
        for weight in ["light", "regular", "bold"] {
            r["cfg"]["fontWeight"] = json!(weight);
            validate(&json!([r])).unwrap();
            let out = render(&r, None, &config).unwrap();
            assert_eq!(out[3]["fontFamily"], "Songti SC");
            assert_eq!(out[3]["fontWeight"], weight);
        }
        r["cfg"]["fontWeight"] = json!("invalid");
        assert!(validate(&json!([r])).is_err());
        r["cfg"]["fontWeight"] = json!("bold");
        r["cfg"]["fontFamily"] = json!(42);
        assert!(validate(&json!([r])).is_err());
    }
    #[test]
    fn barrage_outline_defaults_and_limits() {
        let mut r = rule();
        let config = notification::config(0);
        let out = render(&r, None, &config).unwrap();
        assert_eq!(out[3]["strokeColor"], "#000000");
        assert_eq!(out[3]["strokeWidth"], 1.5);
        r["cfg"]["backgroundOpacity"] = json!(0);
        r["cfg"]["strokeColor"] = json!("#224466");
        for width in [0.0, 0.5, 4.0] {
            r["cfg"]["strokeWidth"] = json!(width);
            validate(&json!([r])).unwrap();
            let out = render(&r, None, &config).unwrap();
            assert_eq!(out[3]["strokeColor"], "#224466");
            assert_eq!(out[3]["strokeWidth"], width);
            assert_eq!(out[3]["backgroundOpacity"], 0.0);
        }
        for width in [-0.5, 4.5] {
            r["cfg"]["strokeWidth"] = json!(width);
            assert!(validate(&json!([r])).is_err());
        }
        r["cfg"]["strokeWidth"] = json!(1);
        r["cfg"]["strokeColor"] = json!("bad");
        assert!(validate(&json!([r])).is_err());
    }
    #[test]
    fn barrage_background_is_independent_of_text() {
        let mut r = rule();
        let config = notification::config(0);
        assert_eq!(
            render(&r, None, &config).unwrap()[3]["backgroundOpacity"],
            0.93
        );
        r["cfg"]["inkOpacity"] = json!(65);
        r["cfg"]["barrageBackground"] = json!("#205080");
        for alpha in [0, 40, 100] {
            r["cfg"]["backgroundOpacity"] = json!(alpha);
            validate(&json!([r])).unwrap();
            let out = render(&r, None, &config).unwrap();
            assert_eq!(out[3]["barrageOpacity"], 0.65);
            assert_eq!(out[3]["barrageBackground"], "#205080");
            assert_eq!(out[3]["backgroundOpacity"], alpha as f64 / 100.);
        }
        r["cfg"]["backgroundOpacity"] = json!(101);
        assert!(validate(&json!([r])).is_err());
        r["cfg"]["backgroundOpacity"] = json!(0);
        r["cfg"]["barrageBackground"] = json!("invalid");
        assert!(validate(&json!([r])).is_err());
    }
    #[test]
    fn barrage_content_speed_and_lifetime() {
        let mut r = rule();
        let config = notification::config(0);
        r["cfg"]["speed"] = json!(9);
        let old = render(&r, None, &config).unwrap();
        assert_eq!(old[3]["travelSeconds"], 9.0);
        assert_eq!(old[3]["barrageDuration"], 9000);
        r["cfg"]["line"] = json!("构建完成：{project}");
        for (speed, time) in [(25, 1), (200, 1), (200, 30)] {
            r["cfg"]["scrollSpeed"] = json!(speed);
            r["cfg"]["barrageTime"] = json!(time);
            validate(&json!([r])).unwrap();
            let out = render(&r, None, &config).unwrap();
            assert_eq!(out[3]["message"], "构建完成：App");
            assert_eq!(out[3]["travelSeconds"], 600.0 / speed as f64);
            assert_eq!(out[3]["barrageDuration"], time * 1000);
        }
        r["cfg"]["line"] = json!("");
        let out = render(&r, None, &config).unwrap();
        assert_eq!(out[3]["message"], out[0]["message"]);
    }
    #[test]
    fn full_flash_frequency_is_independent_of_duration() {
        let mut r = rule();
        let config = notification::config(0);
        assert_eq!(render(&r, None, &config).unwrap()[2]["fillFrequency"], 1.5);
        for (hz, seconds) in [(0.5, 1), (1.7, 2), (1.7, 5), (2.5, 5)] {
            r["cfg"]["fillFrequency"] = json!(hz);
            r["cfg"]["fillTime"] = json!(seconds);
            validate(&json!([r])).unwrap();
            let out = render(&r, None, &config).unwrap();
            assert_eq!(out[2]["fillFrequency"], hz);
            assert_eq!(out[2]["flashDuration"], seconds * 1000);
        }
        for invalid in [json!(0.4), json!(2.6), json!("1.5")] {
            r["cfg"]["fillFrequency"] = invalid;
            assert!(validate(&json!([r])).is_err());
        }
    }
    #[test]
    fn edge_trail_defaults_and_limits() {
        let mut r = rule();
        let config = notification::config(0);
        assert_eq!(render(&r, None, &config).unwrap()[1]["edgeTrail"], 20);
        for length in [4, 5, 50, 51] {
            r["cfg"]["edgeTrail"] = json!(length);
            assert_eq!(validate(&json!([r])).is_ok(), (5..=50).contains(&length));
            assert_eq!(render(&r, None, &config).unwrap()[1]["edgeTrail"], length);
        }
    }
    #[test]
    fn edge_speed_is_independent_of_duration() {
        let mut r = rule();
        let config = notification::config(0);
        assert!(render(&r, None, &config).unwrap()[1]["edgeSpeed"].is_null());
        for speed in [25, 100, 200, 400] {
            r["cfg"]["edgeSpeed"] = json!(speed);
            validate(&json!([r])).unwrap();
            let out = render(&r, None, &config).unwrap();
            assert_eq!(out[1]["edgeSpeed"], speed);
            assert_eq!(out[1]["flashDuration"], 3000);
        }
        for speed in [24, 401] {
            r["cfg"]["edgeSpeed"] = json!(speed);
            assert!(validate(&json!([r])).is_err());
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
