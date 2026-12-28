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

#[cfg(test)]
mod tests;

struct Service {
    config: Value,
    tools: Value,
    started: String,
    clock: Instant,
    port: u16,
    allowed: Vec<IpNet>,
    pending: Semaphore,
}
fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
fn failure(error: &str) -> Value {
    json!({"success":false,"error":error})
}
fn response(status: u16, body: Value) -> Response {
    (StatusCode::from_u16(status).unwrap(), Json(body)).into_response()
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
        Self {
            config: notification::config(port),
            port,
            allowed,
            started: now(),
            clock: Instant::now(),
            tools: serde_json::from_str(include_str!("tools.json")).unwrap(),
            pending: Semaphore::new(16),
        }
    }
    fn status(&self) -> Value {
        json!({"success":true,"running":true,"port":self.port,"uptimeSeconds":self.clock.elapsed().as_secs(),"startedAt":self.started})
    }
    fn snapshot(&self) -> Value {
        #[cfg(test)]
        {
            self.config.clone()
        }
        #[cfg(not(test))]
        {
            crate::prefs::current()
        }
    }
    async fn notify(&self, body: &Value) -> (u16, Value) {
        let config = self.snapshot();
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
        let Ok(_permit) = self.pending.try_acquire() else {
            return (503, failure("Too many pending notifications."));
        };
        match notification::send(payload).await {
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
                "serverInfo":{"name":"snotice-http-mcp","version":"0.1.0"},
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
    let path = match req.uri().path() {
        p @ ("/api/status" | "/api/mcp" | "/api/notify") => p,
        _ => "/other",
    };
    let line = format!(
        "{}   {}   {:.8}   {}",
        chrono::Local::now().format("%H:%M:%S"),
        peer.ip(),
        req.method().as_str(),
        path
    );
    let reply = dispatch(service, peer, req).await;
    crate::prefs::record(reply.status().as_u16(), line);
    reply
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
    let mut reply = match (req.method().clone(), req.uri().path()) {
        (Method::GET, "/api/status") => Json(service.status()).into_response(),
        (Method::OPTIONS, "/api/status" | "/api/notify" | "/api/mcp") => {
            StatusCode::NO_CONTENT.into_response()
        }
        (Method::POST, "/api/notify" | "/api/mcp") => {
            let rpc = req.uri().path() == "/api/mcp";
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
            if rpc {
                match service.rpc(&body).await {
                    Some(v) => Json(v).into_response(),
                    None => StatusCode::NO_CONTENT.into_response(),
                }
            } else {
                let (status, v) = service.notify(&body).await;
                response(status, v)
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

pub fn start() -> Result<(), String> {
    let env = |key, default: &str| match std::env::var(key) {
        Ok(v) => Ok(v),
        Err(std::env::VarError::NotPresent) => Ok(default.to_owned()),
        Err(e) => Err(e.to_string()),
    };
    let (path, saved) = crate::prefs::load()?;
    let addr: SocketAddr = env("SNOTICE_BIND", saved["bind"].as_str().unwrap())?
        .parse()
        .map_err(|_| "Invalid SNOTICE_BIND")?;
    let allowed = rules(&env("SNOTICE_ALLOW", saved["allow"].as_str().unwrap())?)?;
    let listener = TcpListener::bind(addr).map_err(|e| format!("{addr}: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let bound = listener.local_addr().map_err(|e| e.to_string())?;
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
    crate::prefs::init(path, saved, service.config.clone());
    let state = Arc::new(service);
    std::thread::Builder::new()
        .name("snotice-http".into())
        .spawn(move || {
            runtime.block_on(async move {
                let listener =
                    tokio::net::TcpListener::from_std(listener).expect("listener registration");
                let app = Router::new().fallback(handle).with_state(state);
                eprintln!("SNotice listening at {bound}");
                axum::serve(
                    listener,
                    app.into_make_service_with_connect_info::<SocketAddr>(),
                )
                .await
                .expect("HTTP service failed");
            });
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}
