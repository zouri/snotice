use crate::notification;
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{ConnectInfo, Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::Utc;
use ipnet::IpNet;
use serde_json::{Value, json};
use std::{
    net::{IpAddr, SocketAddr, TcpListener},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

mod agent;
mod grouping;
#[cfg(test)]
mod tests;

struct Service {
    desktop: crate::platform::Desktop,
    config: Value,
    tools: Value,
    started: String,
    clock: Instant,
    port: u16,
    allowed: Vec<IpNet>,
    pending: Semaphore,
    groups: grouping::Groups<agent::Key>,
}
fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
fn failure(error: &str) -> Value {
    json!({"success":false,"error":error})
}
#[derive(Clone)]
struct Rejection(String);

fn response(status: u16, body: Value) -> Response {
    let reason = body.get("error").and_then(Value::as_str).map(str::to_owned);
    let mut reply = (StatusCode::from_u16(status).unwrap(), Json(body)).into_response();
    if let Some(reason) = reason {
        reply.extensions_mut().insert(Rejection(reason));
    }
    reply
}
pub(crate) fn rules(raw: &str) -> Result<Vec<IpNet>, String> {
    raw.split(',')
        .map(|s| {
            let ip = s.trim();
            ip.parse::<IpNet>()
                .or_else(|_| ip.parse::<IpAddr>().map(IpNet::from))
                .map_err(|_| format!("Invalid IP/CIDR: {ip:?}"))
        })
        .collect()
}

impl Service {
    fn new(port: u16, allowed: Vec<IpNet>) -> Self {
        Self::for_desktop(port, allowed, crate::platform::desktop())
    }
    fn for_desktop(port: u16, allowed: Vec<IpNet>, desktop: crate::platform::Desktop) -> Self {
        let mut tools: Vec<Value> = serde_json::from_str(include_str!("tools.json")).unwrap();
        if !desktop.overlays() {
            let notify = tools
                .iter_mut()
                .find(|t| t["name"] == "snotice_send_notification")
                .unwrap();
            let schema = &mut notify["inputSchema"];
            schema["properties"]
                .as_object_mut()
                .unwrap()
                .retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "title" | "message" | "priority" | "icon" | "payload"
                    )
                });
            schema["required"] = json!(["title", "message"]);
        }
        Self {
            desktop,
            config: notification::config(port),
            port,
            allowed,
            started: now(),
            clock: Instant::now(),
            tools: Value::Array(tools),
            pending: Semaphore::new(16),
            groups: Default::default(),
        }
    }
    fn status(&self) -> Value {
        json!({
            "success":true,
            "running":true,
            "port":self.port,
            "uptimeSeconds":self.clock.elapsed().as_secs(),
            "startedAt":self.started,
            "capabilities":self.desktop.capabilities()
        })
    }
    fn settings(&self) -> Value {
        #[cfg(test)]
        {
            self.config.clone()
        }
        #[cfg(not(test))]
        {
            crate::prefs::current()
        }
    }
    fn snapshot(&self) -> Value {
        let mut config = self.settings();
        for key in ["bind", "allow", "hooks", "services"] {
            config.as_object_mut().unwrap().remove(key);
        }
        config
    }
    async fn notify(&self, body: &Value) -> (u16, Value) {
        let config = self.snapshot();
        if config["showNotifications"] == false {
            return (403, failure("Notifications disabled."));
        }
        let payload = match notification::normalize(body, &config) {
            Ok(p) => p,
            Err(errors) => {
                return (
                    400,
                    json!({"success":false,"error":"Invalid notification request.","validationErrors":errors}),
                );
            }
        };
        match payload["category"].as_str() {
            Some("flash_full" | "flash_edge") if config["showFlash"] == false => {
                return (
                    403,
                    failure("Flash notifications are disabled in current config."),
                );
            }
            Some("barrage") if config["showBarrage"] == false => {
                return (
                    403,
                    failure("Barrage notifications are disabled in current config."),
                );
            }
            _ => {}
        }
        let Ok(delivery) = notification::Delivery::prepare(self.desktop, payload) else {
            return (
                501,
                failure("Notification effect is not supported on this platform."),
            );
        };
        let Ok(_permit) = self.pending.try_acquire() else {
            return (503, failure("Too many pending notifications."));
        };
        match delivery.send().await {
            200 => (
                200,
                json!({"success":true,"message":"Notification sent","timestamp":now()}),
            ),
            403 => (403, failure("System notification permission denied.")),
            _ => (500, failure("Internal server error")),
        }
    }

    // Preserve the existing single-POST JSON-RPC contract, including tool errors in HTTP 200.
    async fn rpc(&self, body: &Value) -> Option<Value> {
        let id = &body["id"];
        let error = |code: i32, message: &str| {
            Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
        };
        let Some(method) = body["method"].as_str() else {
            return error(-32600, "Invalid Request");
        };
        let p = &body["params"];
        if !p.is_null() && !p.is_object() {
            return error(-32602, "Invalid params: expected object.");
        }
        if id.is_null() && matches!(method, "initialize" | "tools/list" | "tools/call") {
            return error(-32600, &format!("Request id is required for {method}."));
        }
        let result = match method {
            "initialize" => json!({
                "protocolVersion":p["protocolVersion"].as_str().filter(|s|!s.trim().is_empty()).unwrap_or("2024-11-05"),
                "capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"snotice-http-mcp","version":env!("CARGO_PKG_VERSION")},
                "instructions":"Call SNotice tools via tools/list and tools/call over /api/mcp."
            }),
            "ping" | "notifications/initialized" if id.is_null() => return None,
            "ping" | "notifications/initialized" => json!({}),
            "tools/list" => json!({"tools":self.tools}),
            "tools/call" => {
                let Some(name) = p["name"].as_str().filter(|s| !s.trim().is_empty()) else {
                    return error(-32602, "tools/call requires string field \"name\".");
                };
                let args = &p["arguments"];
                if !args.is_null() && !args.is_object() {
                    return error(-32602, "tools/call field \"arguments\" must be an object.");
                }
                let (status, content) = match name {
                    "snotice_get_status" => (200, self.status()),
                    "snotice_get_config" => (200, json!({"success":true,"config":self.snapshot()})),
                    "snotice_send_notification" => self.notify(args).await,
                    _ => return error(-32601, &format!("Unknown tool: {name}")),
                };
                let text = format!(
                    "{name} -> HTTP {status}\n{}",
                    serde_json::to_string_pretty(&content).unwrap()
                );
                json!({"content":[{"type":"text","text":text}],"structuredContent":{"body":content,"status":status},"isError":!(200..300).contains(&status)})
            }
            _ => return error(-32601, &format!("Method not found: {method}")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}

async fn handle(
    State(service): State<Arc<Service>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
) -> Response {
    let (reply, entry) = logged_dispatch(service, peer, req).await;
    crate::prefs::record(entry);
    reply
}

fn log_text(value: &str) -> String {
    let mut text: String = value.chars().take(1024).collect();
    if text.len() < value.len() {
        text.push('…');
    }
    text
}

async fn logged_dispatch(
    service: Arc<Service>,
    peer: SocketAddr,
    req: Request,
) -> (Response, crate::prefs::RequestLog) {
    let headers = req.headers();
    let header = |name: &str| {
        headers
            .get(name)
            .map(|v| log_text(&String::from_utf8_lossy(v.as_bytes())))
    };
    let mut http = crate::prefs::HttpDetails {
        path: log_text(req.uri().path()),
        origin: header("origin"),
        user_agent: header("user-agent"),
        reason: None,
    };
    let path = match req.uri().path() {
        p @ ("/api/status" | "/api/mcp") => p,
        p if crate::hooks::path_id(p).is_some() => p,
        _ => "/other",
    };
    let path = path.to_owned();
    let time = chrono::Local::now().format("%H:%M:%S").to_string();
    let method = format!("{:.8}", req.method().as_str());
    let start = Instant::now();
    let mut reply = dispatch(service, peer, req).await;
    http.reason = reply
        .extensions_mut()
        .remove::<Rejection>()
        .map(|r| log_text(&r.0));
    let entry = crate::prefs::RequestLog {
        http: Some(http),
        hook: crate::hooks::path_id(&path).map(str::to_owned),
        code: reply.status().as_u16(),
        time,
        method,
        path,
        peer: peer.to_string(),
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.,
    };
    (reply, entry)
}
async fn dispatch(service: Arc<Service>, peer: SocketAddr, req: Request) -> Response {
    let ip = peer.ip().to_canonical();
    if !service.allowed.iter().any(|net| net.contains(&ip)) {
        return response(403, failure("IP address not allowed."));
    }
    // Only explicitly same-origin local browser requests; CLI clients omit Origin.
    let origin = req.headers().get("origin").cloned();
    if let Some(ref value) = origin {
        let valid = ["localhost", "127.0.0.1", "[::1]"]
            .iter()
            .any(|host| value == format!("http://{host}:{}", service.port).as_str());
        if !valid || !ip.is_loopback() || req.headers().get_all("origin").iter().count() != 1 {
            return response(403, failure("Origin not allowed."));
        }
    }
    let hook = crate::hooks::path_id(req.uri().path()).map(str::to_owned);
    let mut reply = match (req.method().clone(), req.uri().path()) {
        (Method::GET, "/api/status") => Json(service.status()).into_response(),
        (Method::OPTIONS, "/api/status" | "/api/mcp") => StatusCode::NO_CONTENT.into_response(),
        (Method::OPTIONS, _) if hook.is_some() => StatusCode::NO_CONTENT.into_response(),
        (Method::POST, path) if path == "/api/mcp" || hook.is_some() => {
            let Ok(agent) = agent::Event::from_request(&req, ip) else {
                return response(400, failure("Invalid Agent metadata"));
            };
            let bytes = match tokio::time::timeout(
                Duration::from_secs(5),
                to_bytes(req.into_body(), 65536),
            )
            .await
            {
                Err(_) => return response(408, failure("Request timeout.")),
                Ok(Err(_)) => return response(413, failure("Request too large.")),
                Ok(Ok(bytes)) => bytes,
            };
            let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
                return response(400, failure("Request body must be valid JSON."));
            };
            if !body.is_object() {
                return response(400, failure("Request body must be a JSON object."));
            }
            if let Some(id) = hook {
                let config = service.settings();
                let Some(rule) = config["hooks"]
                    .as_array()
                    .and_then(|list| list.iter().find(|r| r["type"] == 0 && r["id"] == id))
                else {
                    return response(404, failure("Trigger not found"));
                };
                if let Some(event) = agent {
                    return event.route(&service, rule, body, &config).await;
                }
                let (code, result) =
                    crate::hooks::fire(rule, &body, &config, &service.pending).await;
                response(code, result)
            } else {
                match service.rpc(&body).await {
                    Some(v) => Json(v).into_response(),
                    None => StatusCode::NO_CONTENT.into_response(),
                }
            }
        }
        _ => {
            // Consume small bodies before reusing an HTTP/1.1 connection after a 404.
            let _ = tokio::time::timeout(Duration::from_secs(1), to_bytes(req.into_body(), 65536))
                .await;
            response(404, failure("Endpoint not found"))
        }
    };
    if let Some(value) = origin {
        reply
            .headers_mut()
            .insert("access-control-allow-origin", value);
        reply.headers_mut().insert(
            "access-control-allow-methods",
            "GET, POST, OPTIONS".parse().unwrap(),
        );
        reply.headers_mut().insert(
            "access-control-allow-headers",
            "Content-Type, Authorization".parse().unwrap(),
        );
    }
    reply
}

fn env(key: &str, default: &str) -> Result<String, String> {
    match std::env::var(key) {
        Ok(v) => Ok(v),
        Err(std::env::VarError::NotPresent) => Ok(default.to_owned()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn bind_address(saved: &Value) -> Result<SocketAddr, String> {
    env("SNOTICE_BIND", saved["bind"].as_str().unwrap())?
        .parse()
        .map_err(|_| "Invalid SNOTICE_BIND".into())
}

pub fn start() -> Result<(), String> {
    let (path, saved) = crate::prefs::load()?;
    let addr = bind_address(&saved)?;
    let allow = env("SNOTICE_ALLOW", saved["allow"].as_str().unwrap())?;
    let allowed = rules(&allow)?;
    let listener = if saved["httpOn"] == false {
        None
    } else {
        Some(TcpListener::bind(addr).map_err(|e| format!("{addr}: {e}"))?)
    };
    let bound = if let Some(l) = &listener {
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
        l.local_addr().map_err(|e| e.to_string())?
    } else {
        addr
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let mut service = Service::new(bound.port(), allowed);
    for (k, v) in saved.as_object().unwrap() {
        if k != "bind" && k != "allow" {
            service.config[k] = v.clone();
        }
    }
    for (key, field) in [
        ("SNOTICE_FLASH", "showFlash"),
        ("SNOTICE_BARRAGE", "showBarrage"),
        ("SNOTICE_SOUND", "showSound"),
    ] {
        let enabled = env(key, &service.config[field].to_string())?
            .parse::<bool>()
            .map_err(|_| format!("{key} must be true or false"))?;
        service.config[field] = json!(enabled);
    }
    service.config["bind"] = json!(bound.to_string());
    service.config["allow"] = json!(allow);
    crate::prefs::init(path, saved, service.config.clone());
    crate::triggers::start(&service.config);
    let (tx, rx) = async_channel::unbounded::<Replacement>();
    let initial = Instance::prepare(runtime, &listener, service)?;
    std::thread::Builder::new()
        .name("snotice-http".into())
        .spawn(move || {
            let mut instance = initial;
            loop {
                let Instance {
                    runtime,
                    listener,
                    service,
                } = instance;
                let next = runtime.block_on(async {
                    if let Some(listener) = listener {
                        let app = Router::new().fallback(handle).with_state(Arc::new(service));
                        tokio::spawn(async move {
                            axum::serve(
                                listener,
                                app.into_make_service_with_connect_info::<SocketAddr>(),
                            )
                            .await
                            .expect("HTTP service failed");
                        });
                    }
                    next_instance(&rx).await
                });
                // Drop existing keep-alive connections when the allow list changes.
                runtime.shutdown_background();
                let Some(replacement) = next else { break };
                instance = replacement;
            }
        })
        .map_err(|e| e.to_string())?;
    HTTP.set(std::sync::Mutex::new((listener, tx)))
        .map_err(|_| "HTTP already started")?;
    if saved_http_enabled() {
        eprintln!("SNotice listening at {bound}");
    }
    Ok(())
}

struct Instance {
    runtime: tokio::runtime::Runtime,
    listener: Option<tokio::net::TcpListener>,
    service: Service,
}
impl Instance {
    fn prepare(
        runtime: tokio::runtime::Runtime,
        listener: &Option<TcpListener>,
        service: Service,
    ) -> Result<Self, String> {
        let listener = {
            let _guard = runtime.enter();
            listener
                .as_ref()
                .map(|l| {
                    let socket = l.try_clone()?;
                    // Set the mode on the exact handle being registered with Tokio.
                    socket.set_nonblocking(true)?;
                    tokio::net::TcpListener::from_std(socket)
                })
                .transpose()
                .map_err(|e| e.to_string())?
        };
        Ok(Self {
            runtime,
            listener,
            service,
        })
    }
}
type Replacement = (
    Instance,
    std::sync::mpsc::SyncSender<tokio::sync::oneshot::Sender<()>>,
);

// Keep serving on the old runtime until the caller has persisted the change.
async fn next_instance(rx: &async_channel::Receiver<Replacement>) -> Option<Instance> {
    while let Ok((candidate, ready)) = rx.recv().await {
        let (commit, decision) = tokio::sync::oneshot::channel();
        if ready.send(commit).is_ok() && decision.await.is_ok() {
            return Some(candidate);
        }
        candidate.runtime.shutdown_background();
    }
    None
}

fn switch(
    tx: &async_channel::Sender<Replacement>,
    instance: Instance,
    save: impl FnOnce() -> Result<Value, String>,
) -> Result<Value, String> {
    let (ready, response) = std::sync::mpsc::sync_channel(0);
    tx.try_send((instance, ready))
        .map_err(|_| "服务线程已退出")?;
    let commit = response
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|_| "服务切换失败")?;
    let config = save()?;
    commit.send(()).map_err(|_| "服务线程已退出")?;
    Ok(config)
}
type Controller = (Option<TcpListener>, async_channel::Sender<Replacement>);
static HTTP: std::sync::OnceLock<std::sync::Mutex<Controller>> = std::sync::OnceLock::new();

#[test]
fn failed_save_keeps_http_worker_available() {
    let candidate = || {
        Instance::prepare(
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap(),
            &None,
            Service::new(8123, vec![]),
        )
        .unwrap()
    };
    let (tx, rx) = async_channel::unbounded();
    let worker = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(next_instance(&rx)).unwrap()
    });
    assert!(switch(&tx, candidate(), || Err("write failed".into())).is_err());
    assert_eq!(switch(&tx, candidate(), || Ok(json!(true))).unwrap(), true);
    drop(worker.join().unwrap());
    assert!(switch(&tx, candidate(), || panic!("saved after worker exit")).is_err());
}
fn saved_http_enabled() -> bool {
    crate::prefs::current()["httpOn"] != false
}
pub fn reconfigure(bind: &str, allow: &str) -> Result<Value, String> {
    if std::env::var_os("SNOTICE_BIND").is_some() || std::env::var_os("SNOTICE_ALLOW").is_some() {
        return Err("服务由 SNOTICE_BIND 或 SNOTICE_ALLOW 环境变量控制".into());
    }
    replace(bind, allow, None)
}
pub fn toggle_http(enabled: bool) -> Result<(), String> {
    let c = crate::prefs::current();
    replace(
        c["bind"].as_str().unwrap(),
        c["allow"].as_str().unwrap(),
        Some(enabled),
    )
    .map(drop)
}
fn replace(bind: &str, allow: &str, toggle: Option<bool>) -> Result<Value, String> {
    let addr: SocketAddr = bind.parse().map_err(|_| "监听地址格式无效")?;
    if addr.port() == 0 {
        return Err("端口须为 1 到 65535".into());
    }
    let allowed = rules(allow)?;
    let mut controller = HTTP.get().ok_or("服务未启动")?.lock().unwrap();
    let listener = if !toggle.unwrap_or_else(saved_http_enabled) {
        None
    } else if let Some(old) = &controller.0
        && old.local_addr().ok() == Some(addr)
    {
        Some(old.try_clone().map_err(|e| e.to_string())?)
    } else {
        Some(TcpListener::bind(addr).map_err(|e| format!("{addr}: {e}"))?)
    };
    if let Some(l) = &listener {
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
    }
    let instance = Instance::prepare(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?,
        &listener,
        Service::new(addr.port(), allowed),
    )?;
    let config = switch(&controller.1, instance, || {
        if let Some(on) = toggle {
            crate::prefs::set("httpOn", json!(on))?;
            Ok(crate::prefs::current())
        } else {
            crate::prefs::update_network(&addr.to_string(), allow)
        }
    })?;
    controller.0 = listener;
    Ok(config)
}
