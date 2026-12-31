use std::{
    fs,
    io::{self, Write},
    path::Path,
};

fn entry(exe: &str) -> Option<String> {
    if exe.contains(['\n', '\r']) {
        return None;
    }
    // Desktop Entry values are unescaped before interpreting quoted Exec arguments.
    let mut arg = String::new();
    for c in exe.chars() {
        match c {
            '%' => arg.push_str("%%"),
            '\\' => arg.push_str(r"\\\\"),
            '"' | '$' | '`' => {
                arg.push_str(r"\\");
                arg.push(c)
            }
            _ => arg.push(c),
        }
    }
    Some(format!(
        "[Desktop Entry]\nType=Application\nName=SNotice\nExec=\"{arg}\"\nTerminal=false\nX-SNotice-Managed=true\n"
    ))
}

fn update(dir: &Path, content: &str, change: i32) -> io::Result<i32> {
    let file = dir.join("net.zouri.snotice.desktop");
    let saved = match fs::read_to_string(&file) {
        Ok(value) => Some(value),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if change == -1 {
        return Ok(i32::from(saved.as_deref() == Some(content)));
    }
    if saved
        .as_ref()
        .is_some_and(|s| !s.lines().any(|l| l == "X-SNotice-Managed=true"))
    {
        return Ok(-1);
    }
    match change {
        1 => {
            fs::create_dir_all(dir)?;
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            tmp.write_all(content.as_bytes())?;
            tmp.persist(file)?;
            Ok(1)
        }
        0 => {
            if saved.is_some() {
                fs::remove_file(file)?
            }
            Ok(0)
        }
        _ => Ok(-1),
    }
}
pub fn login_item(change: i32) -> i32 {
    let Some(dir) = dirs::config_dir() else {
        return -1;
    };
    let Some(content) = std::env::current_exe()
        .ok()
        .and_then(|p| entry(p.to_str()?))
    else {
        return -1;
    };
    update(&dir.join("autostart"), &content, change).unwrap_or(-1)
}

#[test]
fn desktop_entry_quotes_paths_without_running_commands() {
    let value = entry("/opt/My %app/$test").unwrap();
    assert!(value.contains(r#"Exec="/opt/My %%app/\\$test""#));
    assert!(entry("/tmp/bad\nExec=oops").is_none());
}
