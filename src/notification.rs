use serde_json::Value;

pub async fn send(payload: Value) -> i32 {
    if matches!(
        payload["category"].as_str(),
        Some("flash_full" | "flash_edge" | "barrage")
    ) || (!crate::platform::CUSTOM_MOVIES && payload["category"] == "animation")
    {
        return crate::effects::send(payload).await;
    }
    if payload["category"] != "sound" {
        return crate::platform::send(payload).await;
    }
    tokio::task::spawn_blocking(move || {
        let name = payload["soundName"]
            .as_str()
            .unwrap_or(crate::platform::DEFAULT_TONE);
        let volume = payload["soundVolume"].as_f64().unwrap_or(0.2);
        crate::media::play(name, volume, payload["soundPreview"] == true, None).map_or(500, |_| 200)
    })
    .await
    .unwrap_or(500)
}
pub use snotice_core::notification::*;
