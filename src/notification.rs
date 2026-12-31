use serde_json::Value;
use snotice_core::desktop::{Desktop, Route};
pub use snotice_core::notification::*;

pub enum Delivery {
    Native(Value),
    #[cfg(not(target_os = "macos"))]
    Overlay(Value),
    Audio {
        tone: crate::media::ResolvedTone,
        volume: f64,
        preview: bool,
    },
}
impl Delivery {
    pub fn prepare(desktop: Desktop, payload: Value) -> Result<Self, (u16, String)> {
        match desktop.route(&payload).map_err(|e| (501, e.to_owned()))? {
            Route::Native => {
                if payload["category"] == "animation"
                    && let Some(file) = payload["animation"]
                        .as_str()
                        .and_then(|s| s.strip_prefix("custom:"))
                    && !crate::media::root("Effects")
                        .map_err(|e| (422, e))?
                        .join(file)
                        .is_file()
                {
                    return Err((422, format!("动画文件缺失: {file}")));
                }
                Ok(Self::Native(payload))
            }
            #[cfg(not(target_os = "macos"))]
            Route::Overlay => Ok(Self::Overlay(payload)),
            #[cfg(target_os = "macos")]
            Route::Overlay => Err((501, "macOS 不支持 GPUI 浮窗投递".into())),
            Route::Audio => {
                let id = payload["soundName"]
                    .as_str()
                    .unwrap_or(snotice_core::tones::DEFAULT_TONE);
                let tone = crate::media::ResolvedTone::resolve(id).map_err(|e| (422, e))?;
                Ok(Self::Audio {
                    tone,
                    volume: payload["soundVolume"].as_f64().unwrap_or(0.2),
                    preview: payload["soundPreview"] == true,
                })
            }
        }
    }
    pub async fn send(self) -> i32 {
        match self {
            Self::Native(payload) => crate::platform::send(payload).await,
            #[cfg(not(target_os = "macos"))]
            Self::Overlay(payload) => crate::effects::send(payload).await,
            Self::Audio {
                tone,
                volume,
                preview,
            } => tokio::task::spawn_blocking(move || {
                tone.play(volume, preview, None).map_or(500, |_| 200)
            })
            .await
            .unwrap_or(500),
        }
    }
}
