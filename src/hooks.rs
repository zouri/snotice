use crate::notification::Delivery;
use serde_json::{Value, json};
pub use snotice_core::hooks::*;
use tokio::sync::Semaphore;

fn prepare(
    desktop: crate::platform::Desktop,
    payloads: Vec<Value>,
) -> Result<Vec<Delivery>, (u16, String)> {
    payloads
        .into_iter()
        .map(|payload| Delivery::prepare(desktop, payload))
        .collect()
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
    // File-backed tones may live on a slow or network-mounted data directory.
    let desktop = crate::platform::desktop();
    let prepared = if payloads.iter().any(|p| {
        p["category"] == "sound"
            && p["soundName"]
                .as_str()
                .is_some_and(|id| !id.starts_with("builtin:"))
    }) {
        match tokio::task::spawn_blocking(move || prepare(desktop, payloads)).await {
            Ok(result) => result,
            Err(_) => return fail(500, "提示音检查失败"),
        }
    } else {
        prepare(desktop, payloads)
    };
    let deliveries = match prepared {
        Ok(d) => d,
        Err((code, reason)) => return fail(code, &reason),
    };
    let code = send_all(deliveries).await;
    if code != 200 {
        return fail(code, "通知投递失败");
    }
    (200, json!({"success":true,"id":rule["id"]}))
}

async fn send_all(deliveries: Vec<Delivery>) -> u16 {
    // A pending system permission prompt must not hold up the other effects.
    let mut tasks = tokio::task::JoinSet::new();
    for delivery in deliveries {
        tasks.spawn(delivery.send());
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
    let deliveries = prepare(crate::platform::desktop(), payloads).map_err(|(_, reason)| reason)?;
    let permit = crate::triggers::PENDING
        .try_acquire()
        .map_err(|_| "待处理通知过多")?;
    crate::triggers::runtime()?.spawn(async move {
        let _permit = permit;
        send_all(deliveries).await;
    });
    Ok(())
}

#[test]
fn missing_tone_rejects_the_batch_unless_sound_is_disabled() {
    use crate::platform::Desktop;
    let missing = format!("custom:{}.wav", uuid::Uuid::new_v4());
    let mut rule =
        json!({"name":"test","fields":[],"body":"hello","fx":[0,4],"cfg":{"tone":missing}});
    let mut config = crate::notification::config(0);
    for desktop in [
        Desktop::MacOS,
        Desktop::Windows,
        Desktop::X11,
        Desktop::Wayland,
    ] {
        rule["cfg"]["tone"] = json!(missing);
        config["showSound"] = json!(true);
        let batch = render(&rule, None, &config).unwrap();
        let Err((code, error)) = prepare(desktop, batch) else {
            panic!("missing file accepted")
        };
        assert_eq!(code, 422);
        assert!(error.contains(missing.strip_prefix("custom:").unwrap()));
        config["showSound"] = json!(false);
        let batch = prepare(desktop, render(&rule, None, &config).unwrap()).unwrap();
        assert!(matches!(batch.as_slice(), [Delivery::Native(_)]));
        config["showSound"] = json!(true);
        rule["cfg"]["tone"] = json!("builtin:rise");
        let batch = prepare(desktop, render(&rule, None, &config).unwrap()).unwrap();
        assert!(matches!(
            batch.as_slice(),
            [Delivery::Native(_), Delivery::Audio { .. }]
        ));
    }
}
