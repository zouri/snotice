use super::Gate;
use mqtt5::broker::{
    BrokerConfig, MqttBroker, PasswordAuthProvider, StorageBackendType,
    events::{
        BrokerEventHandler, ClientConnectEvent, ClientDisconnectEvent, ClientPublishEvent,
        PublishAction,
    },
};
use serde_json::Value;
use std::{
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};
use tokio::runtime::Runtime;

struct Events {
    clients: Arc<AtomicUsize>,
    gate: Mutex<Gate>,
}
type Callback<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
impl BrokerEventHandler for Events {
    fn on_client_connect<'a>(&'a self, _: ClientConnectEvent) -> Callback<'a, ()> {
        self.clients.fetch_add(1, Ordering::Relaxed);
        crate::command(12);
        Box::pin(async {})
    }
    fn on_client_disconnect<'a>(&'a self, _: ClientDisconnectEvent) -> Callback<'a, ()> {
        let _ = self
            .clients
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
        crate::command(12);
        Box::pin(async {})
    }
    fn on_client_publish<'a>(&'a self, event: ClientPublishEvent) -> Callback<'a, PublishAction> {
        if !event.retain {
            self.gate.lock().unwrap().accept(
                Some("builtin"),
                "MQTT",
                event.client_id.to_string(),
                event.topic.to_string(),
                &event.payload,
            );
        }
        Box::pin(async { PublishAction::Continue })
    }
}

pub(super) struct Local {
    pub config: Value,
    clients: Arc<AtomicUsize>,
    stop: tokio::task::AbortHandle,
    thread: Option<thread::JoinHandle<()>>,
}
impl Drop for Local {
    fn drop(&mut self) {
        self.stop.abort();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
impl Local {
    pub fn clients(&self) -> usize {
        self.clients.load(Ordering::Relaxed)
    }
    pub fn running(&self) -> bool {
        !self.stop.is_finished()
    }
    pub fn start(config: &Value) -> Result<Self, String> {
        let clients = Arc::new(AtomicUsize::new(0));
        let addr = if config["lan"] == true {
            "0.0.0.0"
        } else {
            "127.0.0.1"
        };
        let mut settings = BrokerConfig {
            bind_addresses: vec![
                format!("{addr}:{}", config["port"])
                    .parse()
                    .map_err(|_| "无效端口")?,
            ],
            max_clients: 64,
            max_packet_size: 65536,
            max_subscriptions_per_client: 64,
            max_retained_messages: 128,
            max_retained_message_size: 65536,
            session_expiry_interval: std::time::Duration::ZERO,
            sys_topics_enabled: false,
            event_handler: Some(Arc::new(Events {
                clients: clients.clone(),
                gate: Mutex::new(Gate::new()),
            })),
            ..Default::default()
        };
        settings.storage_config.backend = StorageBackendType::Memory;
        settings.storage_config.enable_persistence = false;
        let auth = if config["auth"] == true {
            let provider = PasswordAuthProvider::new();
            provider
                .add_user(
                    config["user"].as_str().ok_or("缺少用户名")?,
                    config["password"].as_str().ok_or("缺少密码")?,
                )
                .map_err(|e| e.to_string())?;
            Some(provider)
        } else {
            None
        };
        // Dropping this isolated runtime closes all client sessions as well as the listener.
        let rt: Runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let mut broker = rt
            .block_on(MqttBroker::with_config(settings))
            .map_err(|e| format!("启动 MQTT 失败：{e}"))?;
        if let Some(auth) = auth {
            broker = broker.with_auth_provider(Arc::new(auth))
        }
        let handle = rt.spawn(async move {
            if let Err(e) = broker.run().await {
                eprintln!("MQTT: {e}");
                crate::command(12)
            }
        });
        let stop = handle.abort_handle();
        let thread = thread::Builder::new()
            .name("snotice-broker".into())
            .spawn(move || {
                let _ = rt.block_on(handle);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            config: config.clone(),
            clients,
            stop,
            thread: Some(thread),
        })
    }
}
