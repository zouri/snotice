use super::*;
use snotice_core::agent::{AgentId, EventKind};
use std::{collections::HashMap, sync::Mutex};

const WINDOW: Duration = Duration::from_secs(2);
const MAX_GROUPS: usize = 64;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(super) struct Event {
    agent: AgentId,
    kind: EventKind,
    host: String,
    source_pid: Option<i32>,
}

type Key = (String, Event, Value);
pub(super) type Groups = Mutex<HashMap<Key, u32>>;

impl Event {
    pub(super) fn from_request(req: &Request, ip: IpAddr) -> Result<Option<Self>, ()> {
        let headers = req.headers();
        if !ip.is_loopback() || headers.contains_key("origin") {
            return Ok(None);
        }
        let read = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).ok_or(());
        let (agent, kind) =
            if headers.contains_key("x-snotice-agent") || headers.contains_key("x-snotice-event") {
                if headers.contains_key("x-snotice-codex")
                    || ["x-snotice-agent", "x-snotice-event"]
                        .iter()
                        .any(|k| headers.get_all(*k).iter().count() != 1)
                {
                    return Err(());
                }
                let agent = AgentId::parse(read("x-snotice-agent")?).ok_or(())?;
                (agent, agent.unified(read("x-snotice-event")?).ok_or(())?)
            } else if headers.contains_key("x-snotice-codex") {
                (
                    AgentId::Codex,
                    AgentId::Codex.native(read("x-snotice-codex")?).ok_or(())?,
                )
            } else {
                return Ok(None);
            };
        let host = headers
            .get("x-snotice-host")
            .and_then(|v| v.to_str().ok())
            .filter(|s| s.len() <= 64)
            .unwrap_or_default()
            .to_owned();
        let source_pid = if agent != AgentId::Codex
            && headers.get_all("x-snotice-source-pid").iter().count() == 1
        {
            read("x-snotice-source-pid")
                .ok()
                .and_then(|s| s.parse::<i32>().ok())
        } else {
            None
        };
        Ok(Some(Self {
            agent,
            kind,
            host,
            source_pid,
        }))
    }

    fn policy(&self, service: &Service, config: &Value) -> snotice_core::agent::Policy {
        snotice_core::agent::Policy::new(self.agent, self.kind, service.desktop, config)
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
        let target = policy.target(self.source_pid);
        crate::hooks::fire_batch(rule, body, config, &service.pending, count, target).await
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
        let mut groups = service.agents.lock().unwrap();
        if let Some(count) = groups.get_mut(&key) {
            *count = count.saturating_add(1);
        } else {
            if groups.len() >= MAX_GROUPS {
                return response(503, failure("待聚合通知过多"));
            }
            groups.insert(key.clone(), 1);
            // Return to the agent immediately. Use a fixed deadline so a burst cannot starve delivery.
            let service = service.clone();
            tokio::spawn(async move {
                tokio::time::sleep(WINDOW).await;
                let count = service.agents.lock().unwrap().remove(&key).unwrap();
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
                        peer: event.agent.label().into(),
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
        assert!(Event::from_request(&req, ip).unwrap().is_some());
        assert!(
            Event::from_request(&req, "192.0.2.1".parse().unwrap())
                .unwrap()
                .is_none()
        );
        req.headers_mut()
            .insert("origin", "http://localhost".parse().unwrap());
        assert!(Event::from_request(&req, ip).unwrap().is_none());
        assert!(Event::from_request(&request("x", "Unknown"), ip).is_err());
    }

    #[test]
    fn unified_headers_validate_source_and_keep_codex_policy_local() {
        let ip = "127.0.0.1".parse().unwrap();
        let mut req = request("demo", "Stop");
        let old = Event::from_request(&req, ip).unwrap().unwrap();
        req.headers_mut()
            .insert("x-snotice-agent", "codex".parse().unwrap());
        assert!(Event::from_request(&req, ip).is_err());
        req.headers_mut().remove("x-snotice-codex");
        assert!(Event::from_request(&req, ip).is_err());
        req.headers_mut()
            .insert("x-snotice-event", "turn_end".parse().unwrap());
        assert_eq!(Event::from_request(&req, ip).unwrap().unwrap(), old);
        let service = Service::new(38761, rules("127.0.0.1").unwrap());
        for source in ["opencode", "deepseek-harness"] {
            req.headers_mut()
                .insert("x-snotice-agent", source.parse().unwrap());
            let event = Event::from_request(&req, ip).unwrap().unwrap();
            assert_ne!(event, old);
            let policy = event.policy(
                &service,
                &json!({"codexGroup":true,"codexJump":true,"codexQuiet":true}),
            );
            assert!(!policy.group && !policy.quiet && !policy.jump);
        }
        req.headers_mut()
            .insert("x-snotice-event", "permission_request".parse().unwrap());
        assert!(Event::from_request(&req, ip).is_err());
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
        let event = Event::from_request(&request(&id, "Stop"), "127.0.0.1".parse().unwrap())
            .unwrap()
            .unwrap();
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
                assert_eq!(service.agents.lock().unwrap().len(), 1);
                tokio::time::timeout(WINDOW + Duration::from_secs(2), async {
                    while !service.agents.lock().unwrap().is_empty() {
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
                let groups = service.agents.lock().unwrap();
                assert_eq!(groups.len(), 3);
                let event = Event::from_request(&request(&a, "Stop"), peer.ip())
                    .unwrap()
                    .unwrap();
                assert_eq!(groups[&("demo".into(), event, json!({"project":a}))], 2);
            });
    }
}
