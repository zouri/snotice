use crate::{command, prefs};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    process::{Command, Stdio},
    sync::{Mutex, OnceLock, mpsc},
    thread,
    time::Duration,
};

static REPLIES: OnceLock<Mutex<mpsc::Receiver<Value>>> = OnceLock::new();

pub fn child() -> bool {
    REPLIES.get().is_some()
}

// Private inherited pipes: the UI has no listening socket or independent config file.
pub fn connect() -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    REPLIES.set(Mutex::new(rx)).unwrap();
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                break;
            };
            if let Some(tag) = msg["tag"].as_i64() {
                command(tag as i32)
            } else if tx.send(msg).is_err() {
                break;
            }
        }
        command(4);
    });
    let config = ask(json!(["config"]))?;
    prefs::init(Default::default(), json!({}), config);
    Ok(())
}

pub fn ask(request: Value) -> Result<Value, String> {
    let rx = REPLIES.get().unwrap().lock().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let timeout = if request[0] == "preview-tone" { 8 } else { 3 };
    writeln!(
        io::stdout().lock(),
        "{}",
        json!({"id":id,"request":request})
    )
    .map_err(|e| e.to_string())?;
    wait_reply(&rx, &id, Duration::from_secs(timeout))
}

fn wait_reply(rx: &mpsc::Receiver<Value>, id: &str, timeout: Duration) -> Result<Value, String> {
    let start = std::time::Instant::now();
    let reply = loop {
        let msg = rx
            .recv_timeout(timeout.saturating_sub(start.elapsed()))
            .map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => "请求超时，请检查操作结果",
                mpsc::RecvTimeoutError::Disconnected => "主进程连接中断",
            })?;
        if msg["id"] == id {
            break msg;
        }
    };
    if let Some(error) = reply["error"].as_str() {
        Err(error.into())
    } else {
        Ok(reply["value"].clone())
    }
}

use crate::platform;

type TestReply = Mutex<Option<mpsc::Receiver<String>>>;
static TEST: TestReply = Mutex::new(None);

fn test_trigger(request: &Value) -> Result<(), String> {
    let c = prefs::current();
    let rule = c["hooks"]
        .as_array()
        .and_then(|list| list.iter().find(|r| r["id"] == request[1]))
        .ok_or("触发器不存在")?
        .clone();
    let origin = request[3].as_str().unwrap_or("");
    let services = &c["services"];
    let allowed = |rules: &Value| -> Result<bool, String> {
        let ip = origin
            .parse::<std::net::IpAddr>()
            .map_err(|_| "无效来源 IP")?;
        Ok(crate::server::rules(rules.as_str().unwrap_or(""))?
            .iter()
            .any(|net| net.contains(&ip)))
    };
    let service = |key: &str, id: &Value| {
        services[key]
            .as_array()
            .and_then(|list| list.iter().find(|v| v["id"] == *id))
            .ok_or("未配置关联服务")
    };
    let (method, path, enabled, valid) = match rule["type"].as_u64() {
        Some(0) => (
            "POST",
            format!("/api/hooks/{}", rule["id"].as_str().unwrap()),
            c["httpOn"] == true,
            allowed(&c["allow"])?,
        ),
        Some(1) => {
            let group = service("groups", &rule["groupId"])?;
            (
                "UDP",
                group["address"].as_str().unwrap().to_owned(),
                group["enabled"] == true,
                allowed(&group["rule"])?,
            )
        }
        Some(2) => {
            let on = if rule["builtin"] == true {
                services["broker"]["on"] == true
            } else {
                service("remotes", &rule["remoteId"])?["enabled"] == true
            };
            (
                "MQTT",
                origin.to_owned(),
                on,
                !origin.is_empty()
                    && !origin.contains(['+', '#'])
                    && rumqttc::matches(origin, rule["rule"].as_str().unwrap()),
            )
        }
        Some(3) => (
            "HOTKEY",
            rule["shortcut"].as_str().unwrap().to_owned(),
            true,
            true,
        ),
        _ => return Err("无效来源".into()),
    };
    let raw = request[2].as_str().unwrap_or("");
    if raw.len() > 65536 || origin.len() > 1024 {
        return Err("请求过长".into());
    }
    let input = serde_json::from_str::<Value>(raw);
    let peer = if method == "HOTKEY" {
        "本机测试".into()
    } else {
        format!("本机测试 · {origin}")
    };
    let mut slot = TEST.lock().unwrap();
    if slot
        .as_ref()
        .is_some_and(|rx| matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)))
    {
        return Err("上次测试仍在执行".into());
    }
    let (tx, rx) = mpsc::channel();
    crate::triggers::runtime()?.spawn(async move {
        let start = std::time::Instant::now();
        let (code, result) = if !enabled {
            (503, json!({"error":"关联服务已停用"}))
        } else if !valid {
            (403, json!({"error":"来源不在白名单内或主题不匹配"}))
        } else if let Ok(body) = input {
            crate::hooks::fire(&rule, &body, &c, &crate::triggers::PENDING).await
        } else {
            (400, json!({"error":"请求体不是有效的 JSON"}))
        };
        prefs::record(prefs::RequestLog {
            http: None,
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            code,
            method: method.into(),
            path,
            peer,
            hook: rule["id"].as_str().map(str::to_owned),
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.,
        });
        let _ = tx.send(format!(
            "{code} · {}",
            result["error"].as_str().unwrap_or("通知已投递")
        ));
    });
    *slot = Some(rx);
    Ok(())
}

pub fn can_save(key: &str) -> bool {
    matches!(
        key,
        "hooks"
            | "services"
            | "httpOn"
            | "codexQuiet"
            | "codexGroup"
            | "codexJump"
            | "terminalJump"
            | "showNotifications"
            | "showSound"
            | "appearance"
            | "showFlash"
            | "showBarrage"
            | "showAnimation"
            | "display"
    )
}

fn refreshes_tray(key: &str) -> bool {
    matches!(key, "showNotifications" | "showSound")
}

fn respond_to(request: Value, events: &mpsc::Sender<Event>) -> Value {
    let value = match request[0].as_str() {
        Some("quit") => {
            // The child exits on pipe EOF when the resident app shuts down.
            command(4);
            Value::Null
        }
        Some("tone-position") => {
            let seconds = request[1].as_f64().unwrap_or(-1.);
            json!(crate::media::tone_position(seconds))
        }
        Some("preview-tone") if request[1].is_null() => {
            crate::media::stop_tone();
            Value::Null
        }
        Some("preview-tone") => {
            if prefs::current()["showSound"] == false {
                return json!({"error":"提示音通道已关闭"});
            }
            let Some(volume @ 1..=100) = request[2].as_u64() else {
                return json!({"error":"请先调高提示音音量"});
            };
            let Some(file) = request[1].as_str().filter(|s| !s.contains('\0')) else {
                return json!({"error":"提示音文件名无效"});
            };
            let (start, end) = if request[3].is_null() {
                (-1., -1.)
            } else {
                match (request[3][0].as_f64(), request[3][1].as_f64()) {
                    (Some(a), Some(b)) if a >= 0. && a < b => (a, b),
                    _ => return json!({"error":"请检查裁剪起止时间"}),
                }
            };
            match crate::media::ResolvedTone::resolve(file).and_then(|tone| {
                tone.play(
                    volume as f64 / 100.,
                    true,
                    (start >= 0.).then_some([start, end]),
                )
            }) {
                Ok(duration) => json!(duration),
                Err(e) => return json!({"error":e}),
            }
        }
        Some("stop") => {
            #[cfg(not(target_os = "macos"))]
            crate::effects::reset();
            platform::stop_effects();
            Value::Null
        }
        Some("sample") if request[1].is_object() => {
            match crate::hooks::sample(request[1].clone(), {
                let events = events.clone();
                move || {
                    let _ = events.send(Event::Tag(20));
                }
            }) {
                Ok(()) => Value::Null,
                Err(e) => return json!({"error":e}),
            }
        }
        Some("test") => match test_trigger(&request) {
            Ok(()) => Value::Null,
            Err(e) => return json!({"error":e}),
        },
        Some("test-result") => {
            let mut slot = TEST.lock().unwrap();
            match slot.as_ref().map(mpsc::Receiver::try_recv) {
                Some(Ok(msg)) => {
                    *slot = None;
                    json!(msg)
                }
                Some(Err(mpsc::TryRecvError::Empty)) => Value::Null,
                _ => return json!({"error":"测试已结束"}),
            }
        }
        Some("config") => prefs::current(),
        Some("agent" | "codex") => {
            use snotice_core::agent::AgentId;
            let (agent, index) = if request[0] == "codex" {
                (AgentId::Codex, 1)
            } else {
                let Some(agent) = request[1].as_str().and_then(AgentId::parse) else {
                    return json!({"error":"未知 Agent"});
                };
                (agent, 2)
            };
            match crate::agent::manage(agent, request[index].as_str().unwrap_or("")) {
                Ok(v) => v,
                Err(e) => return json!({"error":e}),
            }
        }
        Some("triggers") => crate::triggers::status(),
        Some("network") => match crate::server::reconfigure(
            request[1].as_str().unwrap_or(""),
            request[2].as_str().unwrap_or(""),
        ) {
            Ok(v) => v,
            Err(e) => return json!({"error":e}),
        },
        Some("logs") => {
            let mut rows = prefs::LOG.lock().unwrap();
            if request[1] == true {
                rows.clear()
            }
            json!(&*rows)
        }
        Some("save") => {
            let key = request[1].as_str().unwrap_or("");
            if !can_save(key) {
                return json!({"error":"不支持的设置"});
            }
            let result = if key == "httpOn" {
                request[2]
                    .as_bool()
                    .ok_or_else(|| "开关值无效".to_string())
                    .and_then(crate::server::toggle_http)
            } else if matches!(key, "hooks" | "services") {
                crate::triggers::apply(key, request[2].clone())
            } else {
                prefs::set(key, request[2].clone())
            };
            if let Err(e) = result {
                return json!({"error":e});
            }
            if refreshes_tray(key) {
                command(18);
            }
            prefs::current()
        }
        Some("login") => {
            prefs::login_status(request[1].as_i64().unwrap_or(0) as i32);
            Value::Null
        }
        _ => return json!({"error":"bad request"}),
    };
    json!({"value":value})
}

enum Event {
    Tag(i32),
    Request(Value),
    End,
}
pub struct Panel(Option<mpsc::Sender<Event>>);
impl Panel {
    pub fn new() -> Self {
        Self(None)
    }
    pub fn send(&mut self, tag: i32) -> io::Result<()> {
        if let Some(tx) = &self.0
            && tx.send(Event::Tag(tag)).is_ok()
        {
            return Ok(());
        }
        let mut process = Command::new(std::env::current_exe()?)
            .arg("--panel-child")
            .env_remove("SNOTICE_MQTT_PASSWORD")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = process.stdin.take().unwrap();
        let output = process.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(Event::Tag(tag)).unwrap();
        self.0 = Some(tx.clone());
        let events = tx.clone();
        thread::spawn(move || {
            for line in io::BufReader::new(output).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&line)
                    && tx.send(Event::Request(v)).is_err()
                {
                    return;
                }
            }
            let _ = tx.send(Event::End);
        });
        thread::spawn(move || {
            for event in rx {
                let response = match event {
                    Event::Tag(t) => json!({"tag":t}),
                    Event::Request(mut v) => {
                        let mut reply = respond_to(v["request"].take(), &events);
                        reply["id"] = v["id"].take();
                        reply
                    }
                    Event::End => break,
                };
                if writeln!(input, "{response}").is_err() {
                    break;
                }
            }
            drop(input);
            // The child may quit while a custom sound is playing.
            crate::media::stop_tone();
            let _ = process.wait();
        });
        Ok(())
    }
    pub fn request_quit(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|tx| tx.send(Event::Tag(19)).is_ok())
    }
    pub fn refresh_status(&self) {
        if let Some(tx) = &self.0 {
            let _ = tx.send(Event::Tag(7));
        }
    }
    pub fn refresh_settings(&self) {
        if let Some(tx) = &self.0 {
            let _ = tx.send(Event::Tag(16));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_reply_cannot_satisfy_next_request() {
        let (tx, rx) = mpsc::channel();
        assert!(wait_reply(&rx, "a", Duration::ZERO).is_err());
        for id in ["a", "b"] {
            tx.send(json!({"id":id,"value":id})).unwrap();
        }
        assert_eq!(wait_reply(&rx, "b", Duration::from_secs(1)).unwrap(), "b");
    }
    #[test]
    fn playback_failure_is_not_a_duration() {
        let (tx, rx) = mpsc::channel();
        tx.send(json!({"id":"tone","error":"无法播放"})).unwrap();
        assert_eq!(
            wait_reply(&rx, "tone", Duration::from_secs(1)).unwrap_err(),
            "无法播放"
        );
    }
    #[test]
    fn both_tray_toggles_refresh() {
        assert!(refreshes_tray("showSound") && refreshes_tray("showNotifications"));
        assert!(!refreshes_tray("appearance"));
    }
    #[test]
    fn private_messages() {
        let respond = |v| respond_to(v, &mpsc::channel().0);
        assert!(respond(json!(["save", "allow", "0.0.0.0/0"]))["error"].is_string());
        assert!(respond(json!(["save", "bind", "0.0.0.0:1"]))["error"].is_string());
        for key in ["mqtt", "multicast", "defaultFlashDuration", "soundName"] {
            assert!(respond(json!(["save", key, null]))["error"].is_string());
        }
        assert!(respond(json!(["other"]))["error"].is_string());
        let entry = prefs::RequestLog {
            http: None,
            hook: None,
            code: 403,
            time: "12:30:00".into(),
            peer: "[::1]:4567".into(),
            method: "POST".into(),
            path: "/api/hooks/build".into(),
            elapsed_ms: 1.25,
        };
        prefs::record(entry.clone());
        let rows = respond(json!(["logs", false]));
        let id = rows["value"][0]["id"].as_u64().unwrap();
        prefs::record(entry);
        let rows = respond(json!(["logs", false]));
        assert_ne!(rows["value"][0]["id"], id);
        assert_eq!(rows["value"][1]["id"], id);
        assert_eq!(rows["value"][1]["code"], 403);
        assert_eq!(respond(json!(["logs", true]))["value"], json!([]));
    }
}
