use serde_json::Value;
use snotice_core::desktop::{Desktop, Route};
pub use snotice_core::notification::*;

pub struct Delivery {
    route: Route,
    payload: Value,
}
impl Delivery {
    pub fn prepare(desktop: Desktop, payload: Value) -> Result<Self, &'static str> {
        Ok(Self {
            route: desktop.route(&payload)?,
            payload,
        })
    }
    pub async fn send(self) -> i32 {
        let payload = self.payload;
        match self.route {
            Route::Native => return crate::platform::send(payload).await,
            Route::Overlay => return crate::effects::send(payload).await,
            Route::Audio => {}
        }
        tokio::task::spawn_blocking(move || {
            let name = payload["soundName"]
                .as_str()
                .unwrap_or(crate::platform::DEFAULT_TONE);
            let volume = payload["soundVolume"].as_f64().unwrap_or(0.2);
            crate::media::play(name, volume, payload["soundPreview"] == true, None)
                .map_or(500, |_| 200)
        })
        .await
        .unwrap_or(500)
    }
}
