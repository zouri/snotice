use std::{
    ffi::OsString,
    io::{Read, Write},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_millis(500);
const MAX_INPUT: u64 = 1024 * 1024;

fn local_address(mut addr: SocketAddr) -> Result<SocketAddr, &'static str> {
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() {
            Ipv4Addr::LOCALHOST.into()
        } else {
            Ipv6Addr::LOCALHOST.into()
        });
    }
    if !addr.ip().is_loopback() || addr.port() == 0 {
        return Err("requires a local HTTP listener");
    }
    Ok(addr)
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<(), Box<dyn std::error::Error>> {
    let usage = "usage: snotice agent-hook codex <HTTP trigger ID>";
    if !args.next().is_some_and(|v| v == "codex") {
        return Err(usage.into());
    }
    let first = args.next().ok_or(usage)?;
    let managed = first == "--managed";
    let arg = if managed {
        args.next().ok_or(usage)?
    } else {
        first
    };
    // Old managed commands remain notification-only until hooks.json is refreshed.
    let id = if managed && arg == "--review" {
        args.next()
    } else {
        Some(arg)
    }
    .and_then(|v| v.into_string().ok())
    .filter(|id| crate::hooks::valid_id(id) && args.next().is_none())
    .ok_or(usage)?;
    // Ignore obsolete status-only commands until the next repair or uninstall.
    if managed && id == "state" {
        return Ok(());
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err("event too large".into());
    }
    let input: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| "invalid event JSON")?;
    let (_, config) = crate::prefs::load()?;
    notify(&config, &input, &id)
}

fn notify(
    config: &serde_json::Value,
    input: &serde_json::Value,
    id: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    if config["httpOn"] == false {
        return Err("HTTP disabled".into());
    }
    let rule = config["hooks"]
        .as_array()
        .and_then(|rules| rules.iter().find(|r| r["type"] == 0 && r["id"] == id))
        .ok_or("HTTP trigger not found")?;
    let body = snotice_core::agent::codex(input, rule)?.to_string();
    // The adapter has already checked the event against the closed Codex event list.
    let event = input["hook_event_name"].as_str().unwrap();
    let host = if config["codexQuiet"] == true {
        format!("X-SNotice-Host: {}\r\n", crate::platform::codex_host())
    } else {
        String::new()
    };
    let addr = local_address(crate::server::bind_address(config)?)?;
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT)?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    write!(
        stream,
        "POST /api/hooks/{id} HTTP/1.1\r\nHost: {addr}\r\nX-SNotice-Codex: {event}\r\n{host}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    // Only inspect the status. Never relay server output to the hook protocol.
    let mut status = [0; 12];
    stream.read_exact(&mut status)?;
    if &status != b"HTTP/1.1 200" {
        return Err("delivery rejected; check SNotice logs".into());
    }
    Ok(())
}

mod integration;
pub use integration::manage;

#[test]
fn never_forward_to_a_remote_listener() {
    for (bind, target) in [
        ("0.0.0.0:1234", "127.0.0.1:1234"),
        ("[::]:1234", "[::1]:1234"),
    ] {
        assert_eq!(
            local_address(bind.parse().unwrap()).unwrap(),
            target.parse().unwrap()
        );
    }
    assert!(local_address("192.0.2.1:1234".parse().unwrap()).is_err());
}
