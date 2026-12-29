//! Parent-owned inputs, independent of HTTP listener restarts.
mod local;
mod services;
use crate::{prefs, server};
use rumqttc::{
    AsyncClient, Event, Incoming, MqttOptions, QoS, SubscribeReasonCode, TlsConfiguration,
    Transport,
};
use serde_json::{Value, json};
pub use services::{apply, defaults as service_defaults, validate as validate_services};
use std::{
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::Semaphore, task::JoinHandle};

pub fn defaults(key: &str) -> Value {
    if key == "mqtt" {
        json!({"enabled":false,"address":"mqtt://127.0.0.1:1883","filter":"snotice/notify"})
    } else {
        json!({"enabled":false,"address":"239.255.86.42:8643","filter":"192.168.0.0/16,10.0.0.0/8,172.16.0.0/12"})
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    enabled: bool,
    address: String,
    filter: String,
}

fn broker(address: &str) -> Result<(&str, u16, bool), String> {
    let (scheme, endpoint) = address
        .split_once("://")
        .ok_or("请使用 mqtt:// 或 mqtts://")?;
    if !matches!(scheme, "mqtt" | "mqtts") {
        return Err("协议必须为 mqtt 或 mqtts".into());
    }
    let (host, port) = endpoint.rsplit_once(':').ok_or("请填写端口")?;
    let port = port
        .parse::<u16>()
        .ok()
        .filter(|p| *p > 0)
        .ok_or("端口须为 1 到 65535")?;
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        return Err("请填写域名或 IPv4 地址，不要包含账号密码".into());
    }
    Ok((host, port, scheme == "mqtts"))
}

fn parse(key: &str, v: &Value) -> Result<Config, String> {
    let c: Config = serde_json::from_value(v.clone()).map_err(|_| "触发配置不完整")?;
    if c.filter.len() > 1024 || c.filter.chars().any(char::is_control) {
        return Err("过滤条件无效".into());
    }
    match key {
        "multicast" => {
            let group = c
                .address
                .parse::<SocketAddrV4>()
                .map_err(|_| "组播地址格式应为 IPv4:端口")?;
            if !group.ip().is_multicast()
                || group.port() == 0
                || group.ip().octets()[..3] == [224, 0, 0]
            {
                return Err("请使用有效的 IPv4 组播地址和非零端口，避开 224.0.0.x".into());
            }
            if server::rules(&c.filter)?
                .iter()
                .any(|net| !net.addr().is_ipv4())
            {
                return Err("来源白名单仅支持 IPv4".into());
            }
        }
        "mqtt" => {
            broker(&c.address)?;
            if !rumqttc::valid_filter(&c.filter) {
                return Err("MQTT 订阅主题无效".into());
            }
        }
        _ => return Err("未知触发类型".into()),
    }
    Ok(c)
}
pub fn validate(key: &str, v: &Value) -> Result<(), String> {
    parse(key, v).map(drop)
}

type State = Arc<Mutex<String>>;
struct Worker {
    task: Option<JoinHandle<()>>,
    state: State,
}
static WORKERS: Mutex<[Option<Worker>; 2]> = Mutex::new([None, None]);
static RUNTIME: OnceLock<Runtime> = OnceLock::new();
const KEYS: [&str; 2] = ["multicast", "mqtt"];

pub fn status() -> Value {
    let mut v = services::status();
    let workers = WORKERS.lock().unwrap();
    for (key, w) in KEYS.iter().zip(workers.iter()) {
        v[*key] = json!(
            w.as_ref()
                .map(|w| w.state.lock().unwrap().clone())
                .unwrap_or_else(|| "已关闭".into())
        );
    }
    v
}
pub fn start(config: &Value) {
    services::start(config);
    for (i, key) in KEYS.iter().enumerate() {
        if let Err(e) = configure(key, config[*key].clone(), false) {
            WORKERS.lock().unwrap()[i] = Some(Worker {
                state: Arc::new(Mutex::new(e)),
                task: None,
            });
        }
    }
}

pub fn configure(key: &str, value: Value, save: bool) -> Result<(), String> {
    let cfg = parse(key, &value)?;
    let mut workers = WORKERS.lock().unwrap();
    let slot = &mut workers[usize::from(key == "mqtt")];
    let state = Arc::new(Mutex::new("启动中".into()));
    // Prepare fallible resources before committing preferences or stopping the old task.
    let prepared = if !cfg.enabled {
        None
    } else {
        runtime()?;
        if key == "multicast" {
            let addr = cfg.address.parse::<SocketAddrV4>().unwrap();
            let socket = join(addr).map_err(|e| format!("加入组播失败：{e}"))?;
            Some(Input::Udp(socket, addr, server::rules(&cfg.filter)?))
        } else {
            Some(Input::Mqtt(
                Box::new(options(&cfg.address)?),
                vec![cfg.filter],
            ))
        }
    };
    if save {
        prefs::set(key, value)?;
    }
    if let Some(task) = slot.take().and_then(|w| w.task) {
        task.abort();
    }
    if let Some(input) = prepared {
        let task = RUNTIME
            .get()
            .unwrap()
            .spawn(run(input, state.clone(), None));
        *slot = Some(Worker {
            task: Some(task),
            state,
        });
    }
    Ok(())
}

pub(crate) fn runtime() -> Result<&'static Runtime, String> {
    if RUNTIME.get().is_none() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("snotice-iot")
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let _ = RUNTIME.set(rt);
    }
    Ok(RUNTIME.get().unwrap())
}

enum Input {
    Udp(UdpSocket, SocketAddrV4, Vec<ipnet::IpNet>),
    Mqtt(Box<MqttOptions>, Vec<String>),
}
fn join(addr: SocketAddrV4) -> std::io::Result<UdpSocket> {
    use socket2::{Domain, Socket, Type};
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    socket.set_reuse_address(true)?;
    #[cfg(target_os = "macos")]
    socket.set_reuse_port(true)?;
    socket.bind(&addr.into())?;
    socket.join_multicast_v4(addr.ip(), &Ipv4Addr::UNSPECIFIED)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

fn options(address: &str) -> Result<MqttOptions, String> {
    let (host, port, tls) = broker(address)?;
    let mut opts = MqttOptions::new(
        format!(
            "snotice-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_subsec_micros()
        ),
        host,
        port,
    );
    opts.set_keep_alive(Duration::from_secs(30))
        .set_max_packet_size(65536, 65536);
    if tls {
        opts.set_transport(Transport::tls_with_config(TlsConfiguration::Native));
    }
    // Bind environment credentials to a single explicitly trusted endpoint.
    if let Ok(user) = std::env::var("SNOTICE_MQTT_USER") {
        if std::env::var("SNOTICE_MQTT_BROKER").as_deref() != Ok(address) {
            return Err("认证地址须与 SNOTICE_MQTT_BROKER 一致".into());
        }
        opts.set_credentials(
            user,
            std::env::var("SNOTICE_MQTT_PASSWORD").unwrap_or_default(),
        );
    }
    Ok(opts)
}

fn set_status(state: &State, text: String) {
    *state.lock().unwrap() = text;
    crate::command(12);
}
async fn run(input: Input, state: State, source: Option<String>) {
    let mut gate = Gate::new();
    match input {
        Input::Udp(socket, addr, allowed) => {
            let Ok(socket) = tokio::net::UdpSocket::from_std(socket) else {
                set_status(&state, "套接字不可用".into());
                return;
            };
            let mut buf = vec![0; 65536];
            set_status(&state, "监听中".into());
            loop {
                let Ok((len, peer)) = socket.recv_from(&mut buf).await else {
                    set_status(&state, "接收失败".into());
                    return;
                };
                if allowed.iter().any(|net| net.contains(&peer.ip())) {
                    gate.accept(
                        source.as_deref(),
                        "UDP",
                        peer.to_string(),
                        addr.to_string(),
                        &buf[..len],
                    );
                }
            }
        }
        Input::Mqtt(opts, topic) => {
            let host = opts.broker_address().0;
            loop {
                set_status(&state, "连接中".into());
                let (client, mut events) = AsyncClient::new((*opts).clone(), 8);
                let reason = loop {
                    match events.poll().await {
                        Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                            let filters = topic.iter().map(|s| {
                                rumqttc::SubscribeFilter::new(s.clone(), QoS::AtLeastOnce)
                            });
                            if client.subscribe_many(filters).await.is_err() {
                                break "订阅失败";
                            }
                        }
                        Ok(Event::Incoming(Incoming::SubAck(ack))) => {
                            if ack.return_codes.contains(&SubscribeReasonCode::Failure) {
                                break "订阅被拒绝";
                            }
                            set_status(&state, "已订阅".into());
                        }
                        Ok(Event::Incoming(Incoming::Publish(p))) if !p.retain && !p.dup => {
                            gate.accept(
                                source.as_deref(),
                                "MQTT",
                                host.clone(),
                                p.topic,
                                &p.payload,
                            );
                        }
                        Err(_) => break "未连接",
                        _ => {}
                    }
                };
                set_status(&state, format!("{reason}，5 秒后重试"));
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

fn decode(data: &[u8], source: &str) -> Option<Value> {
    let text = std::str::from_utf8(data).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    if text.starts_with('{') {
        serde_json::from_str(text).ok()
    } else {
        Some(json!({"title":source,"message":text}))
    }
}

pub(crate) static PENDING: Semaphore = Semaphore::const_new(8);
struct Gate {
    since: Instant,
    count: u8,
}
impl Gate {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            count: 0,
        }
    }
    fn accept(
        &mut self,
        source: Option<&str>,
        method: &'static str,
        peer: String,
        path: String,
        data: &[u8],
    ) {
        if self.since.elapsed() >= Duration::from_secs(1) {
            *self = Self::new();
        }
        if self.count >= 8 || path.len() > 1024 {
            return;
        }
        self.count += 1;
        if let Some(id) = source {
            services::dispatch(id, method, peer, path, data);
            return;
        }
        let start = Instant::now();
        let body = decode(data, &path);
        tokio::spawn(async move {
            let time = chrono::Local::now().format("%H:%M:%S").to_string();
            let code = match body {
                None => 400,
                Some(body) => {
                    server::Service::deliver(&body, prefs::current(), &PENDING)
                        .await
                        .0
                }
            };
            prefs::record(prefs::RequestLog {
                hook: None,
                code,
                time,
                peer,
                method: method.into(),
                path,
                elapsed_ms: start.elapsed().as_secs_f64() * 1000.,
            });
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inputs_are_opt_in() {
        for key in KEYS {
            let cfg = defaults(key);
            assert!(!parse(key, &cfg).unwrap().enabled);
        }
    }
    #[test]
    fn restrict_multicast_and_sources() {
        let mut c = defaults("multicast");
        for bad in ["127.0.0.1:8643", "224.0.0.1:8643", "239.10.1.1:0"] {
            c["address"] = json!(bad);
            assert!(validate("multicast", &c).is_err());
        }
        c["address"] = json!("239.255.86.42:8643");
        for bad in ["", "::1", "10.0.0.0/99"] {
            c["filter"] = json!(bad);
            assert!(validate("multicast", &c).is_err());
        }
    }
    #[test]
    fn validate_mqtt_subscription() {
        assert_eq!(
            broker("mqtts://iot.local:8883").unwrap(),
            ("iot.local", 8883, true)
        );
        for bad in [
            "mqtt://user:pass@localhost:1883",
            "mqtt://:0",
            "http://iot:80",
            "mqtt://host",
        ] {
            assert!(broker(bad).is_err());
        }
        let mut c = defaults("mqtt");
        c["filter"] = json!("devices/+/events/#");
        assert!(validate("mqtt", &c).is_ok());
        c["filter"] = json!("devices/#/events");
        assert!(validate("mqtt", &c).is_err());
    }
    #[test]
    fn device_messages() {
        assert_eq!(
            decode(b"open", "door"),
            Some(json!({"title":"door","message":"open"}))
        );
        let event = json!({"title":"sensor","category":"flash_edge"});
        assert_eq!(decode(event.to_string().as_bytes(), "test"), Some(event));
        for bad in [b"{".as_slice(), b" ", &[0xff]] {
            assert_eq!(decode(bad, "test"), None);
        }
    }
}
