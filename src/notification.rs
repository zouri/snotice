use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::oneshot;

pub fn config(port: u16) -> Value {
    json!({
        "defaultEdgeStyle":"sweep","display":"primary","previewSeconds":4,"port":port, "autoLaunchOnLogin":false, "showNotifications":true,
        "showFlash":true, "showBarrage":true, "showSound":true,
        "defaultFlashColor":"#FF0000","defaultFlashDuration":500,
        "defaultFlashEdgeWidth":12,"defaultFlashEdgeOpacity":0.92,"defaultFlashEdgeRepeat":2,
        "defaultBarrageColor":"#FFD84D","defaultBarrageDuration":6000,
        "defaultBarrageSpeed":120,"defaultBarrageFontSize":28,"defaultBarrageLane":"top",
        "defaultBarrageRepeat":1,"barrageOpacity":1.0,"soundName":"Default","soundVolume":0.75
    })
}

fn string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}

pub fn normalize(input: &Value, config: &Value) -> Result<Value, Vec<String>> {
    let mut errors = Vec::<String>::new();
    let title = string(&input["title"]);
    let message = string(if input["message"].is_null() {
        &input["body"]
    } else {
        &input["message"]
    });
    let field = |name: &str| string(&input[name]).trim().to_ascii_lowercase();
    let category = field("category");
    let edge = category == "flash_edge";
    let flash = edge || category == "flash_full";
    let barrage = category == "barrage";
    if title.trim().is_empty() {
        errors.push("Field \"title\" is required.".into())
    }
    if !flash && !barrage && message.trim().is_empty() {
        errors.push("Field \"message\" is required for non-overlay notifications.".into())
    }
    for (key, options) in [
        ("priority", ["low", "normal", "high"]),
        ("category", ["flash_full", "flash_edge", "barrage"]),
        ("barrageLane", ["top", "middle", "bottom"]),
    ] {
        if !input[key].is_null() && !options.contains(&field(key).as_str()) {
            errors.push(format!(
                "Field \"{key}\" must be one of: {}.",
                options.join(", ")
            ));
        }
    }
    let mut output = json!({"title": title,"message":message,"category":category,"showSound":config["showSound"]});
    for key in ["soundName", "soundVolume", "barrageOpacity"] {
        output[key] = config[key].clone();
    }
    for (key, default, choices, applicable) in [
        (
            "edgeStyle",
            "defaultEdgeStyle",
            &crate::prefs::STYLES[..],
            edge,
        ),
        (
            "display",
            "display",
            &crate::prefs::DISPLAYS[..],
            flash || barrage,
        ),
    ] {
        if !input[key].is_null() && (!applicable || !choices.contains(&field(key).as_str())) {
            errors.push(format!("Invalid {key} for this category."));
        } else if applicable {
            output[key] = if input[key].is_null() {
                config[default].clone()
            } else {
                json!(field(key))
            };
        }
    }
    let mut edge_fields = false;
    let mut barrage_fields = !input["barrageColor"].is_null()
        || ["top", "middle", "bottom"].contains(&field("barrageLane").as_str());
    for (key, default, integer, applicable) in [
        ("flashDuration", "defaultFlashDuration", true, flash),
        ("edgeWidth", "defaultFlashEdgeWidth", false, edge),
        ("edgeOpacity", "defaultFlashEdgeOpacity", false, edge),
        ("edgeRepeat", "defaultFlashEdgeRepeat", true, edge),
        ("barrageDuration", "defaultBarrageDuration", true, barrage),
        ("barrageSpeed", "defaultBarrageSpeed", false, barrage),
        ("barrageFontSize", "defaultBarrageFontSize", false, barrage),
        ("barrageRepeat", "defaultBarrageRepeat", true, barrage),
    ] {
        let raw = &input[key];
        let number = raw.as_f64().or_else(|| {
            let s = raw.as_str()?.trim();
            if integer {
                s.parse::<i64>().ok().map(|n| n as f64)
            } else {
                s.parse::<f64>().ok()
            }
        });
        if let Some(n) = number {
            edge_fields |= key.starts_with("edge");
            barrage_fields |= key.starts_with("barrage");
            let n = if integer { n.trunc() } else { n };
            if key == "edgeOpacity" {
                if !(0.0..=1.0).contains(&n) {
                    errors.push("Field \"edgeOpacity\" must be between 0 and 1.".into())
                }
            } else if !n.is_finite() || n <= 0. {
                errors.push(format!("Field \"{key}\" must be greater than 0."));
            } else if key == "barrageRepeat" && n > 8. {
                errors.push("Field \"barrageRepeat\" must be less than or equal to 8.".into());
            }
            output[key] = if integer { json!(n as i64) } else { json!(n) };
        } else if applicable {
            output[key] = config[default].clone();
        }
    }
    if !edge && edge_fields {
        errors.push("edgeWidth/edgeOpacity/edgeRepeat require category=flash_edge.".into())
    }
    if !barrage && barrage_fields {
        errors.push("barrageColor/barrageDuration/barrageSpeed/barrageFontSize/barrageLane/barrageRepeat require category=barrage.".into())
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    if flash || barrage {
        let (key, default) = if flash {
            ("flashColor", "defaultFlashColor")
        } else {
            ("barrageColor", "defaultBarrageColor")
        };
        output[key] = if input[key].is_null() {
            config[default].clone()
        } else {
            json!(string(&input[key]))
        };
    }
    if barrage {
        output["barrageLane"] = if input["barrageLane"].is_null() {
            config["defaultBarrageLane"].clone()
        } else {
            json!(field("barrageLane"))
        };
        if message.trim().is_empty() {
            output["message"] = json!(title);
        }
    }
    if input["payload"].is_object() {
        output["payload"] = input["payload"].clone();
    }
    Ok(output)
}

type Reply = oneshot::Sender<i32>;
unsafe extern "C" {
    fn deliver(data: *const u8, len: usize, context: usize, callback: extern "C" fn(usize, i32));
}
extern "C" fn completed(context: usize, status: i32) {
    // Swift calls this exactly once, even when permission was denied or the receiver timed out.
    let reply = unsafe { Box::from_raw(context as *mut Reply) };
    let _ = reply.send(status);
}

pub async fn send(payload: Value) -> i32 {
    let bytes = payload.to_string();
    let (tx, rx) = oneshot::channel::<i32>();
    // deliver copies the buffer synchronously and dispatches AppKit work to the main queue.
    unsafe {
        deliver(
            bytes.as_ptr(),
            bytes.len(),
            Box::into_raw(Box::new(tx)) as usize,
            completed,
        )
    }
    match tokio::time::timeout(Duration::from_secs(45), rx).await {
        Ok(Ok(code)) => code,
        _ => 500,
    }
}
