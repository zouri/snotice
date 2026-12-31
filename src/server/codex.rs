use super::*;
use std::{collections::HashMap, sync::Mutex};

const WINDOW: Duration = Duration::from_secs(2);
const MAX_GROUPS: usize = 64;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(super) struct Event {
    kind: &'static str,
    host: String,
}

type Key = (String, Event, Value);
pub(super) type Groups = Mutex<HashMap<Key, u32>>;

impl Event {
    pub(super) fn from_request(req: &Request, ip: IpAddr) -> Option<Self> {
        let headers = req.headers();
        if !ip.is_loopback() || headers.contains_key("origin") {
            return None;
        }
        let (kind, _) = snotice_core::agent::event(headers.get("x-snotice-codex")?.to_str().ok()?)?;
        let host = headers
            .get("x-snotice-host")
            .and_then(|v| v.to_str().ok())
            .filter(|s| s.len() <= 64)
            .unwrap_or_default()
            .to_owned();
        Some(Self { kind, host })
    }

    fn policy(&self, service: &Service, config: &Value) -> snotice_core::agent::Policy {
        snotice_core::agent::Policy::new(self.kind, service.desktop, config)
    }

    async fn deliver(
        &self,
        service: &Service,
        rule: &Value,
        body: &Value,
        config: &Value,
        count: u32,
    ) -> (u16, Value) {
        let policy = self.policy(service, config);
        if policy.quiet && crate::platform::codex_frontmost(&self.host).await {
            return (200, json!({"success":true,"quiet":true}));
        }
        crate::hooks::fire_batch(rule, body, config, &service.pending, count, policy.jump).await
    }

    pub(super) async fn route(
        self,
        service: &Arc<Service>,
        rule: &Value,
        body: Value,
        config: &Value,
    ) -> Response {
        if rule["enabled"] != true || config["showNotifications"] == false {
            return response(409, failure("触发器已暂停"));
        }
        match crate::hooks::render(rule, Some(&body), config) {
            Err(e) => return response(400, failure(&e)),
            Ok(v) if v.is_empty() => return response(403, failure("通知通道已关闭")),
            _ => {}
        }
        if !self.policy(service, config).group {
            let (code, result) = self.deliver(service, rule, &body, config, 1).await;
            return response(code, result);
        }

        let key = (rule["id"].as_str().unwrap().to_owned(), self, body);
        let mut groups = service.codex.lock().unwrap();
        if let Some(count) = groups.get_mut(&key) {
            *count = count.saturating_add(1);
        } else {
            if groups.len() >= MAX_GROUPS {
                return response(503, failure("待聚合通知过多"));
            }
            groups.insert(key.clone(), 1);
            // Return to Codex immediately. Use a fixed deadline so a burst cannot starve delivery.
            let service = service.clone();
            tokio::spawn(async move {
                tokio::time::sleep(WINDOW).await;
                let count = service.codex.lock().unwrap().remove(&key).unwrap();
                let (id, event, body) = key;
                let config = service.settings();
                let Some(rule) = config["hooks"]
                    .as_array()
                    .and_then(|rules| rules.iter().find(|r| r["type"] == 0 && r["id"] == id))
                else {
                    return;
                };
                let (code, result) = event.deliver(&service, rule, &body, &config, count).await;
                if code != 200 {
                    crate::prefs::record(crate::prefs::RequestLog {
                        http: None,
                        hook: Some(id),
                        code,
                        time: chrono::Local::now().format("%H:%M:%S").to_string(),
                        peer: "Codex".into(),
                        method: "BATCH".into(),
                        path: result["error"].as_str().unwrap_or("聚合投递失败").into(),
                        elapsed_ms: WINDOW.as_millis() as f64,
                    });
                }
            });
        }
        response(200, json!({"success":true,"queued":true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use uuid::Uuid;

    fn request(project: &str, kind: &str) -> Request {
        Request::post("/api/hooks/demo")
            .header("x-snotice-codex", kind)
            .body(axum::body::Body::from(
                json!({"project":project}).to_string(),
            ))
            .unwrap()
    }

    #[test]
    fn metadata_is_local_only() {
        let ip = "127.0.0.1".parse().unwrap();
        let mut req = request("demo", "Stop");
        assert!(Event::from_request(&req, ip).is_some());
        assert!(Event::from_request(&req, "192.0.2.1".parse().unwrap()).is_none());
        req.headers_mut()
            .insert("origin", "http://localhost".parse().unwrap());
        assert!(Event::from_request(&req, ip).is_none());
        assert!(Event::from_request(&request("x", "Unknown"), ip).is_none());
    }

    #[test]
    fn queued_burst_is_rechecked_once_against_paused_settings() {
        let mut service = Service::new(38761, rules("127.0.0.1").unwrap());
        let id = Uuid::new_v4().simple().to_string();
        let rule = json!({"type":0,"id":id,"enabled":true,"name":"test",
            "fields":[],"fx":[0],"body":"done","cfg":{}});
        service.config["hooks"] = json!([rule]);
        service.config["codexGroup"] = json!(true);
        let at_enqueue = service.settings();
        service.config["showNotifications"] = json!(false);
        let service = Arc::new(service);
        let event =
            Event::from_request(&request(&id, "Stop"), "127.0.0.1".parse().unwrap()).unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                for _ in 0..3 {
                    let reply = event
                        .clone()
                        .route(&service, &rule, json!({}), &at_enqueue)
                        .await;
                    assert_eq!(reply.status(), 200);
                }
                assert_eq!(service.codex.lock().unwrap().len(), 1);
                tokio::time::timeout(WINDOW + Duration::from_secs(2), async {
                    while !service.codex.lock().unwrap().is_empty() {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                })
                .await
                .unwrap();
                let log = crate::prefs::LOG.lock().unwrap();
                let codes: Vec<_> = log
                    .iter()
                    .filter(|r| r.request.hook.as_ref() == Some(&id))
                    .map(|r| r.request.code)
                    .collect();
                assert_eq!(codes, [409]);
            });
    }

    #[test]
    fn bursts_do_not_merge_projects_or_event_types() {
        let mut service = Service::new(38761, rules("127.0.0.1").unwrap());
        service.config["hooks"] = json!([{"type":0,"id":"demo","enabled":true,"name":"test",
            "fields":[["project","demo",true]],"fx":[0],"body":"done","cfg":{}}]);
        service.config["codexGroup"] = json!(true);
        let service = Arc::new(service);
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        let peer = "127.0.0.1:2000".parse().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                for (id, kind) in [
                    (&a, "Stop"),
                    (&a, "Stop"),
                    (&a, "SubagentStop"),
                    (&b, "Stop"),
                ] {
                    let (reply, entry) =
                        logged_dispatch(service.clone(), peer, request(id, kind)).await;
                    assert_eq!(reply.status(), 200);
                    assert!(!json!(entry).to_string().contains(id));
                }
                let groups = service.codex.lock().unwrap();
                assert_eq!(groups.len(), 3);
                let event = Event::from_request(&request(&a, "Stop"), peer.ip()).unwrap();
                assert_eq!(groups[&("demo".into(), event, json!({"project":a}))], 2);
            });
    }
}
