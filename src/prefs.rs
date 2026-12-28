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
pub static LOG: Mutex<VecDeque<(u16, String)>> = Mutex::new(VecDeque::new());
pub fn record(code: u16, line: String) {
    let mut log = LOG.lock().unwrap();
    if log.len() == 1000 {
        log.pop_back();
    }
    log.push_front((code, line));
}
unsafe extern "C" {
    pub fn login_item(change: i32) -> i32;
}
fn valid(key: &str, v: &Value) -> bool {
    match key {
        "showFlash" | "showSound" | "showBarrage" => v.is_boolean(),
        "defaultEdgeStyle" => STYLES.contains(&v.as_str().unwrap_or("")),
        "display" => DISPLAYS.contains(&v.as_str().unwrap_or("")),
        "previewSeconds" => matches!(v.as_u64(), Some(2 | 4 | 8)),
        "bind" => v
            .as_str()
            .is_some_and(|s| s.parse::<std::net::SocketAddr>().is_ok()),
        "allow" => v.as_str().is_some_and(|s| crate::server::rules(s).is_ok()),
        _ => false,
    }
}
fn read(path: &Path) -> Result<Value, String> {
    let mut saved = json!({"bind":"127.0.0.1:8642","allow":"127.0.0.1,::1"});
    let data = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(saved),
        Err(e) => return Err(e.to_string()),
    };
    let raw: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    for (k, v) in raw.as_object().ok_or("Expected settings object")? {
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
    write(&p, &v).unwrap();
    assert_eq!(read(&p).unwrap(), v);
    v["allow"] = json!("");
    write(&p, &v).unwrap();
    assert!(read(&p).is_err());
    fs::remove_file(p).unwrap();
}
