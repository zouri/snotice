use serde_json::{Value, json};
use snotice_core::agent::{append_managed, remove_managed};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn target() -> Result<PathBuf, String> {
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
        Ok(m) if !m.is_file() => Err("hooks.json 不是普通文件，未修改".into()),
        Ok(m) if m.len() > 4 * 1024 * 1024 => Err("hooks.json 超过 4 MiB，未修改".into()),
        Ok(_) => fs::read(path).map(Some).map_err(|e| e.to_string()),
    }
}

fn replace(path: &Path, original: &Option<Vec<u8>>, next: &Value) -> Result<(), String> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if let Some(bytes) = original {
        let mut backup = tempfile::Builder::new()
            .prefix("hooks.json.snotice-")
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
        return Err("hooks.json 已被其他程序修改，请重试".into());
    }
    snotice_core::storage::write(path, next).map_err(|e| e.to_string())
}

pub fn manage(action: &str) -> Result<Value, String> {
    let path = target()?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let config = crate::prefs::current();
    let result = update(
        &path,
        exe.to_str().ok_or("程序路径不是 UTF-8")?,
        &config,
        action,
        |rules| crate::triggers::apply("hooks", rules),
    )?;
    Ok(json!({"status":result,"config":crate::prefs::current()}))
}

fn update(
    path: &Path,
    exe: &str,
    config: &Value,
    action: &str,
    mut save: impl FnMut(Value) -> Result<(), String>,
) -> Result<&'static str, String> {
    let original = read(path)?;
    let doc: Value = match &original {
        Some(bytes) => {
            serde_json::from_slice(bytes).map_err(|e| format!("hooks.json 解析失败：{e}"))?
        }
        None => json!({}),
    };
    let mut next = doc.clone();
    let mut rules = config["hooks"].clone();
    let id = || uuid::Uuid::new_v4().simple().to_string();
    let found = remove_managed(&mut next)?;
    if action == "remove" {
        if found != 0 {
            replace(path, &original, &next)?;
        }
        return Ok("off");
    }
    if action == "status" && found == 0 {
        return Ok("off");
    }
    let cmd = crate::platform::hook_executable(exe)?;
    let merged = append_managed(&mut next, &mut rules, &cmd, id);
    let changed = rules != config["hooks"];
    if action == "status" {
        return Ok(if merged.is_ok() && !changed && next == doc {
            "installed"
        } else {
            "partial"
        });
    }
    if action != "install" {
        return Err("未知 Codex 操作".into());
    }
    merged?;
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
    if next != doc
        && let Err(e) = replace(path, &original, &next)
    {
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
        assert!(update(&path, EXE, &cfg, "install", unchanged).is_err());
        assert!(!path.exists());
        cfg["httpOn"] = json!(true);
        let mut rules = Value::Null;
        update(&path, EXE, &cfg, "install", |v| {
            rules = v;
            Ok(())
        })
        .unwrap();
        cfg["hooks"] = rules;
        let first = fs::read(&path).unwrap();
        let mut legacy: Value = serde_json::from_slice(&first).unwrap();
        let hooks = legacy["hooks"].as_object_mut().unwrap();
        assert_eq!(hooks.len(), 2);
        for name in [
            "SessionStart",
            "UserPromptSubmit",
            "Interrupt",
            "SessionEnd",
        ] {
            hooks.insert(name.into(), json!([{"hooks":[{"type":"command","command":"'old' agent-hook codex --managed state","timeout":3}]}]));
        }
        let permission = &mut hooks["PermissionRequest"][0]["hooks"][0];
        assert_eq!(permission["timeout"], 3);
        let command = permission["command"].as_str().unwrap();
        assert!(command.contains("--managed codex_auth_"));
        permission["command"] = json!(command.replace("--managed ", "--managed --review "));
        permission["timeout"] = json!(100);
        fs::write(&path, legacy.to_string()).unwrap();
        assert_eq!(
            update(&path, EXE, &cfg, "status", unchanged).unwrap(),
            "partial"
        );
        update(&path, EXE, &cfg, "install", unchanged).unwrap();
        assert_eq!(fs::read(&path).unwrap(), first);
        update(&path, EXE, &cfg, "remove", unchanged).unwrap();
        assert_eq!(
            update(&path, EXE, &cfg, "status", unchanged).unwrap(),
            "off"
        );
        update(&path, EXE, &cfg, "install", unchanged).unwrap();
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
            update(&path, EXE, &cfg, "status", unchanged).unwrap(),
            "off"
        );
        let mut saved = Value::Null;
        update(&path, EXE, &cfg, "install", |rules| {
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
            update(&path, EXE, &cfg, "status", unchanged).unwrap(),
            "installed"
        );
        update(&path, EXE, &cfg, "install", unchanged).unwrap();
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
            update(&path, EXE, &cfg, "status", unchanged).unwrap(),
            "partial"
        );
        update(&path, "/new/snotice", &cfg, "install", unchanged).unwrap();
        assert_eq!(
            update(&path, "/new/snotice", &cfg, "status", unchanged).unwrap(),
            "installed"
        );
        update(&path, EXE, &cfg, "remove", unchanged).unwrap();
        update(&path, EXE, &cfg, "remove", unchanged).unwrap();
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
                assert!(update(&path, EXE, &config(), action, unchanged).is_err());
                assert_eq!(fs::read_to_string(&path).unwrap(), raw);
            }
        }
        fs::remove_file(&path).unwrap();
        let mut writes = Vec::new();
        assert!(
            update(&path, EXE, &config(), "install", |rules| {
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
