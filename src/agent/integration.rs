use serde_json::{Value, json};
use snotice_core::agent::{
    AgentId,
    managed::{Ownership, append_managed, managed_rules, remove_managed},
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn target(agent: AgentId) -> Result<PathBuf, String> {
    if agent == AgentId::DeepSeekHarness {
        let config = std::path::absolute(snotice_core::storage::config_path()?)
            .map_err(|e| e.to_string())?;
        let path = config.with_file_name("deepseek-harness-hooks.json");
        if path == config {
            return Err("接入文件不能与 SNotice 配置文件同名".into());
        }
        return Ok(path);
    }
    if agent == AgentId::OpenCode {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or(dirs::home_dir().ok_or("找不到用户目录")?.join(".config"));
        if !base.is_absolute() {
            return Err("XDG_CONFIG_HOME 必须是绝对路径".into());
        }
        return Ok(base.join("opencode/plugins/snotice.js"));
    }
    let home = match std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => dirs::home_dir().ok_or("找不到用户目录")?.join(".codex"),
    };
    if !home.is_absolute() {
        return Err("CODEX_HOME 必须是绝对路径".into());
    }
    Ok(home.join("hooks.json"))
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
        Ok(m) if !m.is_file() => Err("接入文件不是普通文件，未修改".into()),
        Ok(m) if m.len() > 4 * 1024 * 1024 => Err("接入文件超过 4 MiB，未修改".into()),
        Ok(_) => fs::read(path).map(Some).map_err(|e| e.to_string()),
    }
}

fn replace(path: &Path, original: &Option<Vec<u8>>, next: Option<&[u8]>) -> Result<(), String> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if let Some(bytes) = original {
        let mut backup = tempfile::Builder::new()
            .prefix(&format!(
                "{}.snotice-",
                path.file_name().unwrap().to_string_lossy()
            ))
            .suffix(".bak")
            .tempfile_in(dir)
            .map_err(|e| e.to_string())?;
        backup
            .write_all(bytes)
            .and_then(|_| backup.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        backup.keep().map_err(|e| e.to_string())?;
    }
    if &read(path)? != original {
        return Err("接入文件已被其他程序修改，请重试".into());
    }
    match next {
        Some(bytes) => snotice_core::storage::write_bytes(path, bytes),
        None => fs::remove_file(path),
    }
    .map_err(|e| e.to_string())
}

pub fn manage(agent: AgentId, action: &str) -> Result<Value, String> {
    let path = target(agent)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let config = crate::prefs::current();
    let result = update(
        agent,
        &path,
        exe.to_str().ok_or("程序路径不是 UTF-8")?,
        &config,
        action,
        |rules| crate::triggers::apply("hooks", rules),
    )?;
    Ok(json!({"path":path,"status":result,"config":crate::prefs::current()}))
}

mod plugin;
fn inspect(
    agent: AgentId,
    bytes: &[u8],
    exe: &str,
    rules: &Value,
    doc: &mut Value,
) -> Result<Ownership, String> {
    // A second installation is not a moved binary.
    let valid_path = |old: &str| {
        let path = Path::new(old);
        old == exe
            || (path.has_root()
                && path.file_name() == Path::new(exe).file_name()
                && matches!(path.try_exists(), Ok(false)))
    };
    if agent == AgentId::OpenCode {
        return Ok(plugin::inspect(bytes, rules, valid_path));
    }
    *doc = serde_json::from_slice(bytes).map_err(|e| format!("接入文件解析失败：{e}"))?;
    remove_managed(agent, doc, |cmd, kind, id| {
        agent.matches_rule(kind, id, rules)
            && crate::platform::hook_path(cmd)
                .as_deref()
                .is_some_and(valid_path)
    })
}

fn update(
    agent: AgentId,
    path: &Path,
    exe: &str,
    config: &Value,
    action: &str,
    mut save: impl FnMut(Value) -> Result<(), String>,
) -> Result<&'static str, String> {
    let original = read(path)?;
    let mut rules = config["hooks"].clone();
    let id = || uuid::Uuid::new_v4().simple().to_string();
    let mut doc = json!({});
    let ownership = match &original {
        Some(bytes) => inspect(agent, bytes, exe, &rules, &mut doc)?,
        None => Ownership::Absent,
    };
    let found = match ownership {
        Ownership::Conflict if action == "status" => return Ok("conflict"),
        Ownership::Conflict => {
            return Err("存在冲突：接入文件已修改或不属于当前安装，未覆盖。".into());
        }
        Ownership::Managed => true,
        Ownership::Absent => false,
    };
    if action == "remove" {
        if found {
            let bytes =
                (agent != AgentId::OpenCode).then(|| serde_json::to_vec_pretty(&doc).unwrap());
            replace(path, &original, bytes.as_deref())?;
        }
        return Ok("off");
    }
    if action == "status" && !found {
        return Ok("off");
    }
    let merged = if agent == AgentId::OpenCode {
        managed_rules(agent, &mut rules, id)
            .map(|ids| plugin::render(&json!({"exe":exe,"rules":ids})))
    } else {
        let cmd = crate::platform::hook_executable(exe)?;
        append_managed(agent, &mut doc, &mut rules, &cmd, id)
            .map(|()| serde_json::to_vec_pretty(&doc).unwrap())
    };
    let changed = rules != config["hooks"];
    let matches = merged.as_ref().is_ok_and(|next| {
        original.as_ref().is_some_and(|old| {
            if agent == AgentId::OpenCode {
                old == next
            } else {
                serde_json::from_slice::<Value>(old).ok().as_ref() == Some(&doc)
            }
        })
    });
    if action == "status" {
        return Ok(if matches && !changed {
            "installed"
        } else {
            "partial"
        });
    }
    if action != "install" {
        return Err("未知 Agent 操作".into());
    }
    let next = merged?;
    if config["httpOn"] != true {
        return Err("请先开启 HTTP 服务".into());
    }
    let addr = super::local_address(
        config["bind"]
            .as_str()
            .ok_or("缺少监听地址")?
            .parse()
            .map_err(|_| "监听地址无效")?,
    )
    .map_err(|_| "请使用本机回环地址监听 HTTP")?;
    if !crate::server::rules(config["allow"].as_str().unwrap_or(""))?
        .iter()
        .any(|net| net.contains(&addr.ip()))
    {
        return Err("请允许本机回环地址访问 HTTP 服务".into());
    }
    if changed {
        save(rules)?;
    }
    if !matches && let Err(e) = replace(path, &original, Some(&next)) {
        if changed {
            save(config["hooks"].clone())
                .map_err(|rollback| format!("{e}；触发器回滚失败：{rollback}"))?;
        }
        return Err(e);
    }
    Ok("installed")
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "/Apps/It's My App/snotice";

    #[test]
    fn independent_installs_repair_and_remove_only_owned_content() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = config();
        for agent in AgentId::ALL {
            let path = dir.path().join(agent.key());
            let mut rules = Value::Null;
            update(agent, &path, EXE, &cfg, "install", |v| {
                rules = v;
                Ok(())
            })
            .unwrap();
            cfg["hooks"] = rules;
            let original = fs::read_to_string(&path).unwrap();
            if agent == AgentId::OpenCode {
                assert!(original.contains("opencode_auth_") && original.contains("opencode_turn_"));
                assert!(!original.contains("codex_auth_"));
            } else if agent == AgentId::DeepSeekHarness {
                assert!(original.contains("agent-hook deepseek-harness --managed dsh_turn_"));
                assert!(!original.contains("PermissionRequest"));
            }
            assert_eq!(
                update(agent, &path, EXE, &cfg, "status", unchanged).unwrap(),
                "installed"
            );
            update(agent, &path, EXE, &cfg, "install", unchanged).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
            assert_eq!(
                update(agent, &path, "/new/snotice", &cfg, "status", unchanged).unwrap(),
                "partial"
            );
            update(agent, &path, "/new/snotice", &cfg, "install", unchanged).unwrap();
        }
        assert_eq!(cfg["hooks"].as_array().unwrap().len(), 5);
        let plugin = dir.path().join("opencode");
        let original = fs::read(&plugin).unwrap();
        let changed = String::from_utf8(original.clone())
            .unwrap()
            .replace("/new/snotice", "/other/tool");
        fs::write(&plugin, &changed).unwrap();
        assert_eq!(
            update(AgentId::OpenCode, &plugin, EXE, &cfg, "status", unchanged).unwrap(),
            "conflict"
        );
        assert!(update(AgentId::OpenCode, &plugin, EXE, &cfg, "install", unchanged).is_err());
        assert_eq!(fs::read_to_string(&plugin).unwrap(), changed);
        fs::write(&plugin, "// local changes").unwrap();
        for action in ["install", "remove"] {
            assert!(update(AgentId::OpenCode, &plugin, EXE, &cfg, action, unchanged).is_err());
            assert_eq!(fs::read_to_string(&plugin).unwrap(), "// local changes");
        }
        fs::write(&plugin, original).unwrap();
        update(AgentId::OpenCode, &plugin, EXE, &cfg, "remove", unchanged).unwrap();
        assert!(!plugin.exists());
        for agent in [AgentId::Codex, AgentId::DeepSeekHarness] {
            assert_eq!(
                update(
                    agent,
                    &dir.path().join(agent.key()),
                    "/new/snotice",
                    &cfg,
                    "status",
                    unchanged
                )
                .unwrap(),
                "installed"
            );
        }
    }

    fn config() -> Value {
        json!({"hooks":[],"httpOn":true,"bind":"127.0.0.1:38761","allow":"127.0.0.1"})
    }

    fn unchanged(_: Value) -> Result<(), String> {
        panic!("unexpected settings write")
    }

    #[test]
    fn fresh_install_requires_http_and_reuses_rules_after_uninstall() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".codex/hooks.json");
        let mut cfg = config();
        cfg["httpOn"] = json!(false);
        assert!(update(AgentId::Codex, &path, EXE, &cfg, "install", unchanged).is_err());
        assert!(!path.exists());
        cfg["httpOn"] = json!(true);
        let mut rules = Value::Null;
        update(AgentId::Codex, &path, EXE, &cfg, "install", |v| {
            rules = v;
            Ok(())
        })
        .unwrap();
        cfg["hooks"] = rules;
        let first = fs::read(&path).unwrap();
        let installed: Value = serde_json::from_slice(&first).unwrap();
        assert_eq!(installed["hooks"].as_object().unwrap().len(), 2);
        for (key, value) in [
            ("timeout", json!(100)),
            ("custom", json!(true)),
            (
                "command",
                json!(
                    "'other' agent-hook codex --managed codex_auth_11111111111111111111111111111111"
                ),
            ),
        ] {
            let mut changed = installed.clone();
            changed["hooks"]["PermissionRequest"][0]["hooks"][0][key] = value;
            fs::write(&path, changed.to_string()).unwrap();
            assert_eq!(
                update(AgentId::Codex, &path, EXE, &cfg, "status", unchanged).unwrap(),
                "conflict"
            );
            for action in ["install", "remove"] {
                assert!(update(AgentId::Codex, &path, EXE, &cfg, action, unchanged).is_err());
                assert_eq!(fs::read_to_string(&path).unwrap(), changed.to_string());
            }
        }
        fs::write(&path, &first).unwrap();
        update(AgentId::Codex, &path, EXE, &cfg, "remove", unchanged).unwrap();
        assert_eq!(
            update(AgentId::Codex, &path, EXE, &cfg, "status", unchanged).unwrap(),
            "off"
        );
        update(AgentId::Codex, &path, EXE, &cfg, "install", unchanged).unwrap();
        assert_eq!(fs::read(&path).unwrap(), first);
    }

    #[test]
    fn install_repair_and_remove_preserve_other_hooks_and_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hooks.json");
        let mut original = json!({"description":"mine","hooks":{
            "Stop":[{"hooks":[{"type":"command","command":"snotice agent-hook codex custom"}]}],
            "PermissionRequest":[{"matcher":"Bash","hooks":[{"type":"command","command":"mine"}]}],
            "SessionStart":[{"hooks":[{"type":"command","command":"other"}]}]
        }});
        let bytes = serde_json::to_vec(&original).unwrap();
        fs::write(&path, &bytes).unwrap();
        let mut cfg = config();
        assert_eq!(
            update(AgentId::Codex, &path, EXE, &cfg, "status", unchanged).unwrap(),
            "off"
        );
        let mut saved = Value::Null;
        update(AgentId::Codex, &path, EXE, &cfg, "install", |rules| {
            crate::hooks::validate(&rules)?;
            saved = rules;
            Ok(())
        })
        .unwrap();
        assert_eq!(saved.as_array().unwrap().len(), 2);
        saved[0]["fx"] = json!([0, 1]);
        cfg["hooks"] = saved;
        let load = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
        let installed = load();
        assert_eq!(installed["hooks"]["Stop"][0], original["hooks"]["Stop"][0]);
        assert_eq!(
            update(AgentId::Codex, &path, EXE, &cfg, "status", unchanged).unwrap(),
            "installed"
        );
        update(AgentId::Codex, &path, EXE, &cfg, "install", unchanged).unwrap();
        assert_eq!(load(), installed);
        let files = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(files.len(), 2);
        assert!(files.iter().any(|p| fs::read(p).unwrap() == bytes));
        let mut modified = installed;
        modified["hooks"]["Stop"][1]["hooks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"command","command":"new"}));
        original["hooks"]["Stop"]
            .as_array_mut()
            .unwrap()
            .push(json!({"hooks":[{"type":"command","command":"new"}]}));
        modified["hooks"]["PermissionRequest"]
            .as_array_mut()
            .unwrap()
            .pop();
        fs::write(&path, modified.to_string()).unwrap();
        assert_eq!(
            update(AgentId::Codex, &path, EXE, &cfg, "status", unchanged).unwrap(),
            "partial"
        );
        update(
            AgentId::Codex,
            &path,
            "/new/snotice",
            &cfg,
            "install",
            unchanged,
        )
        .unwrap();
        assert_eq!(
            update(
                AgentId::Codex,
                &path,
                "/new/snotice",
                &cfg,
                "status",
                unchanged
            )
            .unwrap(),
            "installed"
        );
        update(AgentId::Codex, &path, EXE, &cfg, "remove", unchanged).unwrap();
        update(AgentId::Codex, &path, EXE, &cfg, "remove", unchanged).unwrap();
        assert_eq!(load(), original);
    }

    #[test]
    fn invalid_or_concurrently_changed_files_are_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hooks.json");
        for raw in [
            "{",
            "null",
            r#"{"hooks":{"Stop":{}}}"#,
            r#"{"hooks":{"Stop":[{}]}}"#,
        ] {
            fs::write(&path, raw).unwrap();
            for action in ["install", "remove"] {
                assert!(update(AgentId::Codex, &path, EXE, &config(), action, unchanged).is_err());
                assert_eq!(fs::read_to_string(&path).unwrap(), raw);
            }
        }
        fs::remove_file(&path).unwrap();
        let mut writes = Vec::new();
        assert!(
            update(AgentId::Codex, &path, EXE, &config(), "install", |rules| {
                if writes.is_empty() {
                    fs::write(&path, "external edit").unwrap();
                }
                writes.push(rules);
                Ok(())
            })
            .is_err()
        );
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[1], json!([]));
        assert_eq!(fs::read_to_string(path).unwrap(), "external edit");
    }
}
