use crate::notification;
use serde_json::{Value, json};
pub use snotice_core::hooks::*;
use tokio::sync::Semaphore;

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
    if !payloads.iter().all(crate::platform::supports_payload) {
        return fail(501, "当前平台不支持所选通知效果");
    }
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
    if !payloads.iter().all(crate::platform::supports_payload) {
        return Err("当前平台不支持所选通知效果".into());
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
