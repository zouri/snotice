use crate::{command, prefs};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    process::{Command, Stdio},
    sync::{Mutex, OnceLock, mpsc},
    thread,
    time::Duration,
};

static REPLIES: OnceLock<Mutex<mpsc::Receiver<Value>>> = OnceLock::new();

pub fn child() -> bool {
    REPLIES.get().is_some()
}

// Private inherited pipes: the UI has no listening socket or independent config file.
pub fn connect() -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    REPLIES.set(Mutex::new(rx)).unwrap();
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                break;
            };
            if let Some(tag) = msg["tag"].as_i64() {
                command(tag as i32)
            } else if tx.send(msg).is_err() {
                break;
            }
        }
        command(4);
    });
    let config = ask(json!(["config"]))?;
    prefs::init(Default::default(), json!({}), config);
    Ok(())
}

pub fn ask(request: Value) -> Result<Value, String> {
    let rx = REPLIES.get().unwrap().lock().unwrap();
    writeln!(io::stdout().lock(), "{request}").map_err(|e| e.to_string())?;
    let Ok(reply) = rx.recv_timeout(Duration::from_secs(3)) else {
        command(4);
        return Err("主进程连接中断".into());
    };
    if let Some(error) = reply["error"].as_str() {
        Err(error.into())
    } else {
        Ok(reply["value"].clone())
    }
}

pub fn refresh(clear: bool) {
    if child() {
        match ask(json!(["logs", clear]))
            .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
        {
            Ok(rows) => *prefs::LOG.lock().unwrap() = rows,
            Err(e) => eprintln!("logs: {e}"),
        }
    } else if clear {
        prefs::LOG.lock().unwrap().clear()
    }
}

fn respond(request: Value) -> Value {
    let value = match request[0].as_str() {
        Some("config") => prefs::current(),
        Some("logs") => {
            let mut rows = prefs::LOG.lock().unwrap();
            if request[1] == true {
                rows.clear()
            }
            json!(&*rows)
        }
        Some("save") => {
            let key = request[1].as_str().unwrap_or("");
            if matches!(key, "bind" | "allow") {
                return json!({"error":"restart required"});
            }
            if let Err(e) = prefs::set(key, request[2].clone()) {
                return json!({"error":e});
            }
            prefs::current()
        }
        Some("login") => {
            prefs::login_status(request[1].as_i64().unwrap_or(0) as i32);
            Value::Null
        }
        Some("preview") => {
            if let Some(tag @ (2 | 3)) = request[1].as_i64() {
                command(tag as i32)
            }
            Value::Null
        }
        _ => return json!({"error":"bad request"}),
    };
    json!({"value":value})
}

enum Event {
    Tag(i32),
    Request(Value),
    End,
}
pub struct Panel(Option<mpsc::Sender<Event>>);
impl Panel {
    pub fn new() -> Self {
        Self(None)
    }
    pub fn send(&mut self, tag: i32) -> io::Result<()> {
        if let Some(tx) = &self.0
            && tx.send(Event::Tag(tag)).is_ok()
        {
            return Ok(());
        }
        let mut process = Command::new(std::env::current_exe()?)
            .arg("--panel-child")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = process.stdin.take().unwrap();
        let output = process.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(Event::Tag(tag)).unwrap();
        self.0 = Some(tx.clone());
        thread::spawn(move || {
            for line in io::BufReader::new(output).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&line)
                    && tx.send(Event::Request(v)).is_err()
                {
                    return;
                }
            }
            let _ = tx.send(Event::End);
        });
        thread::spawn(move || {
            for event in rx {
                let response = match event {
                    Event::Tag(t) => json!({"tag":t}),
                    Event::Request(v) => respond(v),
                    Event::End => break,
                };
                if writeln!(input, "{response}").is_err() {
                    break;
                }
            }
            drop(input);
            let _ = process.wait();
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_messages() {
        assert!(respond(json!(["save", "allow", "0.0.0.0/0"]))["error"].is_string());
        assert!(respond(json!(["save", "bind", "0.0.0.0:1"]))["error"].is_string());
        assert!(respond(json!(["other"]))["error"].is_string());
        prefs::record(403, "panel-log-test".into());
        let rows = respond(json!(["logs", false]));
        assert!(
            rows["value"]
                .as_array()
                .unwrap()
                .contains(&json!([403, "panel-log-test"]))
        );
        assert_eq!(respond(json!(["logs", true]))["value"], json!([]));
    }
}
