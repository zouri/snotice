use super::grouping::WINDOW;
use super::*;
use snotice_core::agent::{AgentId, EventKind};
use snotice_core::notification::policy::Policy;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(super) struct Event {
    agent: AgentId,
    kind: EventKind,
    host: String,
    source_pid: Option<i32>,
}

pub(super) type Key = (String, Event, Value);

impl Event {
    pub(super) fn from_request(req: &Request, ip: IpAddr) -> Result<Option<Self>, ()> {
        let headers = req.headers();
        if !ip.is_loopback() || headers.contains_key("origin") {
            return Ok(None);
        }
        let read = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).ok_or(());
        let keys = ["x-snotice-agent", "x-snotice-event"];
        if !keys.iter().any(|k| headers.contains_key(*k)) {
            return Ok(None);
        }
        if keys.iter().any(|k| headers.get_all(*k).iter().count() != 1) {
            return Err(());
        }
        let agent = AgentId::parse(read(keys[0])?).ok_or(())?;
        let kind = agent.unified(read(keys[1])?).ok_or(())?;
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

    fn policy(&self, service: &Service, config: &Value) -> Policy {
        snotice_core::agent::delivery_policy(
            self.agent,
            self.kind,
            service.desktop,
            config,
            self.source_pid,
        )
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
        crate::hooks::fire_batch(
            rule,
            body,
            config,
            &service.pending,
            count,
            policy.target,
            policy.quiet().then_some(&self.host),
        )
        .await
    }

    pub(super) async fn route(
        self,
        service: &Arc<Service>,
        rule: &Value,
        body: Value,
        config: &Value,
    ) -> Response {
        if !self.policy(service, config).group() {
            let (code, result) = self.deliver(service, rule, &body, config, 1).await;
            return response(code, result);
        }

        if let Err((code, result)) = crate::hooks::checked_batch(rule, &body, config) {
            return response(code, result);
        }
        let key = (rule["id"].as_str().unwrap().to_owned(), self, body);
        let svc = service.clone();
        if grouping::enqueue(
            &service.groups,
            key,
            move |(id, event, body), count| async move {
                let service = svc;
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
            },
        )
        .is_err()
        {
            return response(503, failure("待聚合通知过多"));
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
            .header("x-snotice-agent", "codex")
            .header("x-snotice-event", kind)
            .body(axum::body::Body::from(
                json!({"project":project}).to_string(),
            ))
            .unwrap()
    }

    #[test]
    fn metadata_is_local_only() {
        let ip = "127.0.0.1".parse().unwrap();
        let mut req = request("demo", "turn_end");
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
        let mut req = request("demo", "turn_end");
        let service = Service::new(38761, rules("127.0.0.1").unwrap());
        let codex = Event::from_request(&req, ip).unwrap().unwrap();
        req.headers_mut()
            .append("x-snotice-agent", "codex".parse().unwrap());
        assert!(Event::from_request(&req, ip).is_err());
        req.headers_mut().remove("x-snotice-agent");
        assert!(Event::from_request(&req, ip).is_err());
        for source in ["opencode", "deepseek-harness"] {
            req.headers_mut()
                .insert("x-snotice-agent", source.parse().unwrap());
            let event = Event::from_request(&req, ip).unwrap().unwrap();
            assert_ne!(event, codex);
            let policy = event.policy(
                &service,
                &json!({"codexGroup":true,"codexJump":true,"codexQuiet":true}),
            );
            assert!(
                !policy.group()
                    && !policy.quiet()
                    && policy.target == snotice_core::notification::policy::ClickTarget::None
            );
        }
        req.headers_mut()
            .insert("x-snotice-event", "permission_request".parse().unwrap());
        assert!(Event::from_request(&req, ip).is_err());
    }

    #[test]
    fn immediate_requests_obey_all_notification_gates() {
        let mut svc = Service::new(38761, rules("127.0.0.1").unwrap());
        svc.config["codexGroup"] = json!(true);
        svc.config["codexQuiet"] = json!(true);
        let svc = Arc::new(svc);
        let rule = json!({"type":0,"id":"demo","enabled":true,"name":"test","fields":[],"fx":[1],"body":"test","cfg":{}});
        let ip = "127.0.0.1".parse().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                for agent in ["codex", "opencode"] {
                    let mut req = request("demo", "permission_request");
                    req.headers_mut()
                        .insert("x-snotice-agent", agent.parse().unwrap());
                    let event = Event::from_request(&req, ip).unwrap().unwrap();
                    for (enabled, global, flash, expected) in [
                        (false, true, true, 409),
                        (true, false, true, 409),
                        (true, true, false, 403),
                    ] {
                        let mut rule = rule.clone();
                        rule["enabled"] = json!(enabled);
                        let mut config = svc.settings();
                        config["showNotifications"] = json!(global);
                        config["showFlash"] = json!(flash);
                        let reply = event.clone().route(&svc, &rule, json!({}), &config).await;
                        assert_eq!(reply.status(), expected);
                    }
                }
                assert!(svc.groups.lock().unwrap().is_empty());
            });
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
        let event = Event::from_request(&request(&id, "turn_end"), "127.0.0.1".parse().unwrap())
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
                assert_eq!(service.groups.lock().unwrap().len(), 1);
                tokio::time::timeout(WINDOW + Duration::from_secs(2), async {
                    while !service.groups.lock().unwrap().is_empty() {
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
    fn bursts_do_not_merge_projects() {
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
                for (id, kind) in [(&a, "turn_end"), (&a, "turn_end"), (&b, "turn_end")] {
                    let (reply, entry) =
                        logged_dispatch(service.clone(), peer, request(id, kind)).await;
                    assert_eq!(reply.status(), 200);
                    assert!(!json!(entry).to_string().contains(id));
                }
                let groups = service.groups.lock().unwrap();
                assert_eq!(groups.len(), 2);
                let event = Event::from_request(&request(&a, "turn_end"), peer.ip())
                    .unwrap()
                    .unwrap();
                assert_eq!(groups[&("demo".into(), event, json!({"project":a}))], 2);
            });
    }
}
