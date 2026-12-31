use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
struct Entry {
    name: Option<String>,
    clip: Option<[f64; 2]>,
}
pub(super) struct Catalog {
    path: PathBuf,
    entries: BTreeMap<String, Entry>,
}

fn valid([start, end]: [f64; 2], duration: f64) -> bool {
    start >= 0. && start < end && end <= duration
}

impl Catalog {
    fn read(dir: &Path) -> Result<Self, String> {
        let path = dir.join(".snotice.json");
        let entries = match fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|e| format!("素材信息损坏：{e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e.to_string()),
        };
        Ok(Self { path, entries })
    }
    pub fn open(dir: &Path, files: &[String]) -> Result<Self, String> {
        let mut catalog = Self::read(dir)?;
        let mut changed = false;
        for file in files {
            if !catalog.entries.contains_key(file)
                && let Some(entry) = legacy(&dir.join(file))?
            {
                catalog.entries.insert(file.clone(), entry);
                changed = true;
            }
        }
        if changed {
            catalog.save()?;
        }
        Ok(catalog)
    }
    fn save(&self) -> Result<(), String> {
        snotice_core::storage::write(
            &self.path,
            &serde_json::to_value(&self.entries).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
    }
    pub fn name<'a>(&'a self, file: &'a str) -> &'a str {
        self.entries
            .get(file)
            .and_then(|e| e.name.as_deref())
            .unwrap_or(file)
    }
    pub fn clip(&self, file: &str, duration: f64) -> Option<[f64; 2]> {
        self.entries.get(file)?.clip.filter(|c| valid(*c, duration))
    }
    // Playback may precede the first launch of the settings child. Never write here.
    pub fn playback(dir: &Path, file: &str, duration: f64) -> Result<Option<[f64; 2]>, String> {
        let catalog = Self::read(dir)?;
        if catalog.entries.contains_key(file) {
            return Ok(catalog.clip(file, duration));
        }
        Ok(legacy(&dir.join(file))?
            .and_then(|e| e.clip)
            .filter(|c| valid(*c, duration)))
    }
    pub fn rename(&mut self, files: &[String], file: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty()
            || name.len() > 1024
            || name.contains(['/', '\\'])
            || name.chars().any(char::is_control)
        {
            return Err("素材名称无效".into());
        }
        let key = name.to_lowercase();
        if files
            .iter()
            .any(|f| f != file && self.name(f).to_lowercase() == key)
        {
            return Err("已有同名素材".into());
        }
        self.entries.entry(file.to_owned()).or_default().name = Some(name.to_owned());
        self.save()
    }
    pub fn trim(&mut self, file: &str, times: [f64; 2], duration: f64) -> Result<(), String> {
        if !valid(times, duration) {
            return Err("请检查裁剪起止时间".into());
        }
        self.entries.entry(file.to_owned()).or_default().clip =
            (times != [0., duration]).then_some(times);
        self.save()
    }
    pub fn remove(&mut self, file: &str) -> Result<(), String> {
        if self.entries.remove(file).is_some() {
            self.save()?;
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn legacy(path: &Path) -> Result<Option<Entry>, String> {
    let attr = |key: &str| xattr::get(path, key).map_err(|e| e.to_string());
    let name = attr("net.zouri.snotice.displayName")?.and_then(|data| String::from_utf8(data).ok());
    let clip = attr("net.zouri.snotice.clip")?.and_then(|data| serde_json::from_slice(&data).ok());
    Ok((name.is_some() || clip.is_some()).then_some(Entry { name, clip }))
}

#[cfg(not(target_os = "macos"))]
fn legacy(_: &Path) -> Result<Option<Entry>, String> {
    Ok(None)
}
