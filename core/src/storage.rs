use serde_json::Value;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

pub fn config_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("SNOTICE_CONFIG") {
        return Ok(path.into());
    }
    dirs::config_dir()
        .map(|dir| dir.join("net.zouri.snotice").join("config.json"))
        .ok_or_else(|| "Cannot locate user configuration directory".into())
}

pub fn write(path: &Path, saved: &Value) -> io::Result<()> {
    write_bytes(path, &serde_json::to_vec_pretty(saved)?)
}
pub fn write_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    // Same directory keeps replacement atomic; NamedTempFile is private on Unix.
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[test]
fn replaces_existing_config() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/config.json");
    write(&path, &Value::Null).unwrap();
    write(&path, &Value::Bool(true)).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"true");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o077,
            0
        );
    }
}
