use super::{Input, Worker, join, local::Local, options, run, runtime};
use crate::{hooks, prefs, server};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex},
    time::Instant,
};

pub fn defaults() -> Value {
    json!({"groups":[],"remotes":[],"broker":{"port":1883,"lan":false,"auth":false,"on":false}})
}
fn entries<'a>(services: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    services[key].as_array().into_iter().flatten()
}
pub fn validate(services: &Value) -> Result<(), String> {
    let broker = &services["broker"];
    if !matches!(broker["port"].as_u64(), Some(1..=65535))
        || ["auth", "lan", "on"]
            .iter()
            .any(|k| !broker[*k].is_boolean())
    {
        return Err("内置 MQTT 配置无效".into());
    }
    if broker["lan"] == true && broker["auth"] != true {
        return Err("局域网访问需要启用认证".into());
    }
    if broker["auth"] == true
        && (!broker["user"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty() && s.len() <= 128)
            || !broker["password"]
                .as_str()
                .is_some_and(|s| (8..=256).contains(&s.len())))
    {
        return Err("请输入用户名及至少 8 字节的密码".into());
    }
    let mut ids = HashSet::from([
        "builtin",
        "hotkeyErrors",
        "http",
        "clients",
        "broker",
        "error",
    ]);
    let mut addresses = HashSet::new();
    for key in ["groups", "remotes"] {
        let list = services[key].as_array().ok_or("缺少服务列表")?;
        if list.len() > 64 {
            return Err("每类服务最多 64 个".into());
        }
        for v in list {
            let id = v["id"].as_str().unwrap_or("");
            let addr = v["address"].as_str().ok_or("缺少服务地址")?;
            if !hooks::valid_id(id)
                || !ids.insert(id)
                || !addresses.insert(addr.to_ascii_lowercase())
                || !v["name"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 256)
                || !v["enabled"].is_boolean()
            {
                return Err("服务编号、名称、地址或开关无效或重复".into());
            }
            if key == "groups" {
                super::validate_group(addr, v["rule"].as_str().ok_or("缺少来源白名单")?)?;
            } else {
                super::broker(addr)?;
            }
        }
    }
    Ok(())
}

fn source(rule: &Value) -> Option<&str> {
    match rule["type"].as_u64() {
        Some(1) => rule["groupId"].as_str(),
        Some(2) if rule["builtin"] == true => Some("builtin"),
        Some(2) => rule["remoteId"].as_str(),
        _ => None,
    }
}
fn validate_links(services: &Value, rules: &Value) -> Result<(), String> {
    for rule in rules.as_array().ok_or("触发器列表无效")? {
        if let Some(id) = source(rule) {
            let key = if rule["type"] == 1 {
                "groups"
            } else {
                "remotes"
            };
            if !(rule["type"] == 2 && rule["builtin"] == true)
                && !entries(services, key).any(|s| s["id"] == id)
            {
                return Err(format!(
                    "触发器「{}」引用的服务不存在，不能删除",
                    rule["name"].as_str().unwrap_or("")
                ));
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Manager {
    hotkeys: HashSet<i32>,
    hotkey_errors: Vec<String>,
    local: Option<Local>,
    inputs: HashMap<String, (Value, Worker)>,
    errors: HashMap<String, String>,
}
static MANAGER: LazyLock<Mutex<Manager>> = LazyLock::new(Default::default);

pub fn status() -> Value {
    let manager = MANAGER.lock().unwrap();
    let mut out = json!(manager.errors);
    out["hotkeyErrors"] = json!(manager.hotkey_errors);
    for (key, (_, worker)) in &manager.inputs {
        out[key] = json!(*worker.state.lock().unwrap());
    }
    if let Some(local) = &manager.local {
        out["builtin"] = json!(if local.running() {
            "运行中"
        } else {
            "已停止"
        });
        out["clients"] = json!(local.clients());
    }
    out
}

fn prepare(entry: &Value, topics: &[String], group: bool) -> Result<Input, String> {
    let addr = entry["address"].as_str().unwrap();
    if group {
        let addr = addr.parse().map_err(|_| "组播地址错误")?;
        Ok(Input::Udp(
            join(addr).map_err(|e| format!("加入组播失败：{e}"))?,
            addr,
            server::rules(entry["rule"].as_str().unwrap())?,
        ))
    } else {
        Ok(Input::Mqtt(Box::new(options(addr)?), topics.to_vec()))
    }
}

pub fn start(config: &Value) {
    if let Err(e) = reconcile(&config["services"], &config["hooks"], None) {
        eprintln!("services: {e}")
    }
}
pub fn apply(key: &str, value: Value) -> Result<(), String> {
    let mut config = prefs::current();
    config[key] = value.clone();
    reconcile(&config["services"], &config["hooks"], Some((key, value)))
}
fn reconcile(services: &Value, rules: &Value, save: Option<(&str, Value)>) -> Result<(), String> {
    validate(services)?;
    hooks::validate(rules)?;
    validate_links(services, rules)?;
    let mut manager = MANAGER.lock().unwrap();
    let mut errors = HashMap::new();
    let mut wanted = HashSet::new();
    let mut prepared = Vec::new();
    for key in ["groups", "remotes"] {
        let group = key == "groups";
        for entry in entries(services, key).filter(|s| s["enabled"] == true) {
            let id = entry["id"].as_str().unwrap();
            let mut topics: Vec<_> = rules
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| source(r) == Some(id) && r["enabled"] == true)
                .filter_map(|r| r["rule"].as_str().map(str::to_owned))
                .collect();
            topics.sort();
            topics.dedup();
            if !group && topics.is_empty() {
                continue;
            }
            wanted.insert(id);
            let signature = json!([entry["address"], entry["rule"], topics]);
            if manager
                .inputs
                .get(id)
                .is_some_and(|(old, w)| *old == signature && !w.task.is_finished())
            {
                continue;
            }
            match prepare(entry, &topics, group) {
                Ok(input) => {
                    runtime()?;
                    prepared.push((id.to_owned(), signature, input));
                }
                Err(e) if save.is_none() => {
                    errors.insert(id.to_owned(), e);
                }
                Err(e) => return Err(e),
            }
        }
    }
    let broker = &services["broker"];
    let keep = manager
        .local
        .as_ref()
        .is_some_and(|b| b.config == *broker && b.running());
    let local = if broker["on"] == true && !keep {
        if manager
            .local
            .as_ref()
            .is_some_and(|b| b.config["port"] == broker["port"] && b.running())
        {
            return Err("请先关闭内置 MQTT，再修改同一端口的认证或监听范围".into());
        }
        match Local::start(broker) {
            Ok(b) => Some(b),
            Err(e) if save.is_none() => {
                errors.insert("builtin".into(), e);
                None
            }
            Err(e) => return Err(e),
        }
    } else {
        None
    };
    if save.is_none() || matches!(save, Some(("hooks", _))) {
        manager.hotkey_errors = crate::hotkeys::apply(&mut manager.hotkeys, rules, save.is_some())?;
    } else if let Some((key, v)) = save {
        prefs::set(key, v)?
    }
    if !keep {
        manager.local = local;
    }
    manager.errors = errors;
    manager.inputs.retain(|id, (_, worker)| {
        if wanted.contains(id.as_str()) {
            true
        } else {
            worker.task.abort();
            false
        }
    });
    for (id, signature, input) in prepared {
        let state = Arc::new(Mutex::new("启动中".into()));
        if let Some((_, worker)) = manager.inputs.remove(&id) {
            worker.task.abort();
        }
        let task = runtime()?.spawn(run(input, state.clone(), id.clone()));
        manager
            .inputs
            .insert(id, (signature, Worker { task, state }));
    }
    Ok(())
}

fn matches(rule: &Value, id: &str, topic: &str) -> bool {
    source(rule) == Some(id)
        && rule["enabled"] == true
        && (rule["type"] == 1
            || rule["rule"]
                .as_str()
                .is_some_and(|filter| rumqttc::matches(topic, filter)))
}

fn current_rule<'a>(live: &'a Value, original: &Value, id: &str, topic: &str) -> Option<&'a Value> {
    if live["showNotifications"] == false {
        return None;
    }
    let rule = live["hooks"]
        .as_array()?
        .iter()
        .find(|r| r["id"] == original["id"])?;
    if !matches(rule, id, topic) {
        return None;
    }
    let services = &live["services"];
    let enabled = if id == "builtin" {
        services["broker"]["on"] == true
    } else {
        let key = if rule["type"] == 1 {
            "groups"
        } else {
            "remotes"
        };
        entries(services, key).any(|s| s["id"] == id && s["enabled"] == true)
    };
    enabled.then_some(rule)
}

pub(super) fn dispatch(id: &str, method: &'static str, peer: String, path: String, data: &[u8]) {
    let start = Instant::now();
    let config = prefs::current();
    let body = serde_json::from_slice::<Value>(data).unwrap_or_default();
    let id = id.to_owned();
    tokio::spawn(async move {
        for rule in config["hooks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| matches(r, &id, &path))
        {
            let live = prefs::current();
            let Some(rule) = current_rule(&live, rule, &id, &path) else {
                continue;
            };
            let code = hooks::fire(rule, &body, &live, &super::PENDING).await.0;
            prefs::record(prefs::RequestLog {
                http: None,
                time: chrono::Local::now().format("%H:%M:%S").to_string(),
                code,
                peer: peer.clone(),
                path: path.clone(),
                method: method.into(),
                hook: rule["id"].as_str().map(str::to_owned),
                elapsed_ms: start.elapsed().as_secs_f64() * 1000.,
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rumqttc::{Client, Event, Incoming, MqttOptions, QoS};
    use std::{net::TcpListener, time::Duration};

    #[test]
    fn pending_batch_rechecks_rules_and_service() {
        let rule = json!({"id":"a","type":2,"builtin":true,"enabled":true,"rule":"x"});
        let mut live = json!({"hooks":[rule],"services":{"broker":{"on":true}}});
        assert!(current_rule(&live, &rule, "builtin", "x").is_some());
        for path in [
            "/showNotifications",
            "/hooks/0/enabled",
            "/services/broker/on",
        ] {
            live["showNotifications"] = json!(true);
            let mut changed = live.clone();
            *changed.pointer_mut(path).unwrap() = json!(false);
            assert!(current_rule(&changed, &rule, "builtin", "x").is_none());
        }
        live["hooks"] = json!([]);
        assert!(current_rule(&live, &rule, "builtin", "x").is_none());
    }
    #[test]
    fn references_and_filters() {
        let mut services = defaults();
        services["groups"] = json!([{"name":"房间","id":"g","enabled":true,"address":"239.10.10.1:19000","rule":"10.0.0.0/8"}]);
        services["remotes"] =
            json!([{"name":"设备","id":"r","enabled":true,"address":"mqtt://localhost:1883"}]);
        validate(&services).unwrap();
        let rules = json!([{"type":1,"groupId":"g","enabled":true},{"type":2,"remoteId":"r","rule":"home/+/alarm","enabled":true}]);
        validate_links(&services, &rules).unwrap();
        assert!(matches(&rules[1], "r", "home/kitchen/alarm"));
        assert!(!matches(&rules[1], "r", "home/kitchen/light"));
        assert!(!matches(&rules[1], "builtin", "home/kitchen/alarm"));
        services["groups"] = json!([]);
        assert!(validate_links(&services, &rules).is_err());
        services["broker"]["lan"] = json!(true);
        assert!(validate(&services).is_err());
    }

    #[test]
    fn authenticated_broker_routes_publish_and_releases_port() {
        let port = TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut services = defaults();
        services["broker"] = json!({"on":true,"auth":true,"lan":false,"user":"tester","password":"sample-only","port":port});
        validate(&services).unwrap();
        let mut config = crate::notification::config(0);
        config["services"] = services.clone();
        config["hooks"] = json!([{"type":2,"builtin":true,"id":"local-test","enabled":true,
            "rule":"home/+/alarm","fields":[["required","yes",true]],"name":"报警","fx":[0],"body":"{required}"}]);
        hooks::validate(&config["hooks"]).unwrap();
        prefs::init(Default::default(), json!({}), config);
        let broker = Local::start(&services["broker"]).unwrap();
        let connect = |password: &str| {
            let mut opts = MqttOptions::new("integration-test", "127.0.0.1", port);
            opts.set_credentials("tester", password);
            Client::new(opts, 8)
        };
        let timeout = Duration::from_secs(5);
        let (_client, mut denied) = connect("wrong");
        assert!(denied.recv_timeout(timeout).unwrap().is_err());
        drop(denied);
        let (client, mut session) = connect("sample-only");
        assert!(matches!(
            session.recv_timeout(timeout).unwrap().unwrap(),
            Event::Incoming(Incoming::ConnAck(_))
        ));
        client
            .publish("home/kitchen/alarm", QoS::AtLeastOnce, false, "{}")
            .unwrap();
        while !matches!(
            session.recv_timeout(timeout).unwrap().unwrap(),
            Event::Incoming(Incoming::PubAck(_))
        ) {}
        let start = Instant::now();
        while !prefs::LOG
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.request.hook.as_deref() == Some("local-test") && e.request.code == 400)
        {
            assert!(
                start.elapsed() < timeout,
                "MQTT publish did not reach validation"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(broker);
        TcpListener::bind(("127.0.0.1", port)).unwrap();
    }
}
