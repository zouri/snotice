use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
pub const STYLES: [&str; 6] = ["sweep", "pulse", "dual", "dash", "corner", "rainbow"];
pub const DISPLAYS: [&str; 3] = ["primary", "cursor", "all"];
static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
struct Store {
    path: PathBuf,
    saved: Value,
    live: Value,
}
const SOUNDS: [&str; 4] = ["Default", "Glass", "Ping", "Pop"];
#[derive(Clone, serde::Serialize)]
pub struct HttpDetails {
    pub path: String,
    pub origin: Option<String>,
    pub user_agent: Option<String>,
    pub reason: Option<String>,
}
#[derive(Clone, serde::Serialize)]
pub struct RequestLog {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http: Option<HttpDetails>,
    #[serde(default)]
    pub hook: Option<String>,
    pub code: u16,
    pub time: String,
    pub peer: String,
    pub method: String,
    pub path: String,
    pub elapsed_ms: f64,
}
#[derive(serde::Serialize)]
pub struct LoggedRequest {
    id: u64,
    #[serde(flatten)]
    pub request: RequestLog,
}
pub static LOG: Mutex<VecDeque<LoggedRequest>> = Mutex::new(VecDeque::new());
pub fn record(entry: RequestLog) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let mut log = LOG.lock().unwrap();
    if log.len() == 1000 {
        log.pop_back();
    }
    log.push_front(LoggedRequest {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        request: entry,
    });
}
unsafe extern "C" {
    pub fn login_item(change: i32) -> i32;
}
fn valid(key: &str, v: &Value) -> bool {
    match key {
        "hooks" => crate::hooks::validate(v).is_ok(),
        "services" => crate::triggers::validate_services(v).is_ok(),
        "showNotifications" | "httpOn" => v.is_boolean(),
        "defaultFlashColor" | "defaultBarrageColor" => v.as_str().is_some_and(|s| {
            s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
        }),
        "defaultFlashEdgeOpacity" | "barrageOpacity" | "soundVolume" => {
            v.as_f64().is_some_and(|n| (0.1..=1.).contains(&n))
        }
        "defaultFlashDuration" => matches!(v.as_u64(), Some(100..=10000)),
        "defaultBarrageSpeed" => matches!(v.as_u64(), Some(40..=600)),
        "defaultBarrageFontSize" => matches!(v.as_u64(), Some(12..=72)),
        "defaultBarrageLane" => matches!(v.as_str(), Some("top" | "middle" | "bottom")),
        "soundName" => SOUNDS.contains(&v.as_str().unwrap_or("")),
        "appearance" => matches!(v.as_str(), Some("system" | "light" | "dark")),
        "showFlash" | "showSound" | "showBarrage" | "showAnimation" => v.is_boolean(),
        "defaultEdgeStyle" => STYLES.contains(&v.as_str().unwrap_or("")),
        "display" => DISPLAYS.contains(&v.as_str().unwrap_or("")),
        "bind" => v
            .as_str()
            .is_some_and(|s| s.parse::<std::net::SocketAddr>().is_ok()),
        "allow" => v.as_str().is_some_and(|s| crate::server::rules(s).is_ok()),
        _ => false,
    }
}
fn read(path: &Path) -> Result<Value, String> {
    let mut saved = json!({"bind":"127.0.0.1:38761","allow":"127.0.0.1,::1","hooks":[]});
    saved["httpOn"] = json!(true);
    saved["services"] = crate::triggers::service_defaults();
    let data = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(saved),
        Err(e) => return Err(e.to_string()),
    };
    let raw: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    for (k, v) in raw.as_object().ok_or("Expected settings object")? {
        // Ignore retired settings; the next save drops them.
        if matches!(k.as_str(), "multicast" | "mqtt" | "previewSeconds") {
            continue;
        }
        if !valid(k, v) {
            return Err(format!("Invalid config field: {k}"));
        }
        saved[k] = v.clone();
    }
    Ok(saved)
}
pub fn load() -> Result<(PathBuf, Value), String> {
    let path = match std::env::var_os("SNOTICE_CONFIG") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(std::env::var_os("HOME").ok_or("HOME missing")?)
            .join("Library/Application Support/net.zouri.snotice/config.json"),
    };
    let saved = read(&path)?;
    Ok((path, saved))
}
pub fn init(path: PathBuf, saved: Value, mut live: Value) {
    live["autoLaunchOnLogin"] = json!(unsafe { login_item(-1) } == 1);
    STORE
        .set(Mutex::new(Store { path, saved, live }))
        .ok()
        .unwrap();
}
pub fn current() -> Value {
    STORE.get().unwrap().lock().unwrap().live.clone()
}
pub fn sync_child(config: Value) {
    if crate::panel::child() {
        STORE.get().unwrap().lock().unwrap().live = config;
    }
}
pub fn update_network(bind: &str, allow: &str) -> Result<Value, String> {
    let mut store = STORE.get().unwrap().lock().unwrap();
    if crate::panel::child() {
        store.live = crate::panel::ask(json!(["network", bind, allow]))?;
    } else {
        let mut next = store.saved.clone();
        next["bind"] = json!(bind);
        next["allow"] = json!(allow);
        write(&store.path, &next).map_err(|e| e.to_string())?;
        store.saved = next;
        store.live["port"] = json!(bind.parse::<std::net::SocketAddr>().unwrap().port());
        store.live["bind"] = json!(bind);
        store.live["allow"] = json!(allow);
    }
    Ok(store.live.clone())
}
pub fn login_status(state: i32) {
    let mut store = STORE.get().unwrap().lock().unwrap();
    if crate::panel::child() && store.live["autoLaunchOnLogin"] != (state == 1) {
        let _ = crate::panel::ask(json!(["login", state]));
    }
    store.live["autoLaunchOnLogin"] = json!(state == 1);
}
fn write(path: &Path, saved: &Value) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        f.write_all(&serde_json::to_vec_pretty(saved)?)?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub fn set(key: &str, v: Value) -> Result<(), String> {
    if key == "services" {
        crate::triggers::validate_services(&v)?;
    }
    if key == "hooks" {
        crate::hooks::validate(&v)?;
    }
    if !valid(key, &v) {
        return Err("无效设置".into());
    }
    let mut store = STORE.get().unwrap().lock().unwrap();
    if crate::panel::child() {
        store.live = crate::panel::ask(json!(["save", key, v]))?;
        return Ok(());
    }
    let mut next = store.saved.clone();
    next[key] = v.clone();
    write(&store.path, &next).map_err(|e| e.to_string())?;
    store.saved = next;
    store.live[key] = v;
    Ok(())
}
#[test]
fn roundtrip() {
    let p = std::env::temp_dir().join(format!("sn-test-{}.json", std::process::id()));
    let mut v = read(&p).unwrap();
    v["defaultEdgeStyle"] = json!("dual");
    v["display"] = json!("all");
    v["appearance"] = json!("dark");
    assert!(!valid("appearance", &json!("unknown")));
    write(&p, &v).unwrap();
    assert_eq!(read(&p).unwrap(), v);
    let mut legacy = v.clone();
    legacy["mqtt"] = json!({"enabled":true});
    legacy["multicast"] = json!({"enabled":true});
    legacy["previewSeconds"] = json!(4);
    write(&p, &legacy).unwrap();
    assert_eq!(read(&p).unwrap(), v);
    v["allow"] = json!("");
    write(&p, &v).unwrap();
    assert!(read(&p).is_err());
    fs::remove_file(p).unwrap();
}
