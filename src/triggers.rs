//! Parent-owned inputs, independent of HTTP listener restarts.
mod local;
mod services;
use crate::server;
use rumqttc::{
    AsyncClient, Event, Incoming, MqttOptions, QoS, SubscribeReasonCode, TlsConfiguration,
    Transport,
};
pub use services::{
    apply, defaults as service_defaults, start, status, validate as validate_services,
};
use std::{
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::Semaphore, task::JoinHandle};

pub(crate) fn broker(address: &str) -> Result<(&str, u16, bool), String> {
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

pub(crate) fn group_address(address: &str) -> Result<(), String> {
    let group = address
        .parse::<SocketAddrV4>()
        .map_err(|_| "组播地址格式应为 IPv4:端口")?;
    if !group.ip().is_multicast() || group.port() == 0 || group.ip().octets()[..3] == [224, 0, 0] {
        return Err("请使用有效的 IPv4 组播地址和非零端口，避开 224.0.0.x".into());
    }
    Ok(())
}

pub(crate) fn validate_group(address: &str, filter: &str) -> Result<(), String> {
    group_address(address)?;
    if filter.len() > 1024 || filter.chars().any(char::is_control) {
        return Err("过滤条件无效".into());
    }
    if server::rules(filter)?
        .iter()
        .any(|net| !net.addr().is_ipv4())
    {
        return Err("来源白名单仅支持 IPv4".into());
    }
    Ok(())
}

type State = Arc<Mutex<String>>;
struct Worker {
    task: JoinHandle<()>,
    state: State,
}
static RUNTIME: OnceLock<Runtime> = OnceLock::new();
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
async fn run(input: Input, state: State, source: String) {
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
                        &source,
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
                            gate.accept(&source, "MQTT", host.clone(), p.topic, &p.payload);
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
        source: &str,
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
        services::dispatch(source, method, peer, path, data);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_multicast_and_sources() {
        for bad in ["127.0.0.1:8643", "224.0.0.1:8643", "239.10.1.1:0"] {
            assert!(validate_group(bad, "127.0.0.1").is_err());
        }
        let addr = "239.255.86.42:8643";
        assert!(validate_group(addr, "192.168.0.0/16").is_ok());
        for bad in ["", "::1", "10.0.0.0/99"] {
            assert!(validate_group(addr, bad).is_err());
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
    }
}
