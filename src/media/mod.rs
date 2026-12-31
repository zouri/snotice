//! Shared sound library. The settings process edits metadata; the resident process reads it.
mod audio;
mod builtin;
mod metadata;
use crate::platform;
pub use audio::{ResolvedTone, stop_all, stop_tone, tone_position};
use metadata::Catalog;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: u64 = 20 * 1024 * 1024;
pub(crate) fn root(folder: &str) -> Result<PathBuf, String> {
    Ok(dirs::data_local_dir()
        .ok_or("找不到应用数据目录")?
        .join("net.zouri.snotice")
        .join(folder))
}

fn sound_name(file: &str) -> bool {
    !file.starts_with('.')
        && !file.contains(['/', '\\', ':', '\0'])
        && file.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "wav" | "wave" | "mp3" | "flac" | "aif" | "aiff" | "m4a" | "ogg" | "oga"
            )
        })
}

fn sounds(dir: &Path) -> Result<Vec<String>, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().is_ok_and(|t| t.is_file())
            && let Ok(name) = entry.file_name().into_string()
            && sound_name(&name)
        {
            files.push(name);
        }
    }
    files.sort_by_cached_key(|s| s.to_lowercase());
    Ok(files)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > LIMIT {
        return Err("音频文件不能超过 20 MB".into());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("音频文件不能超过 20 MB".into());
    }
    Ok(bytes)
}

pub fn import(path: &Path) -> Result<String, String> {
    import_into(path, &root("Sounds")?)
}

fn import_into(path: &Path, dir: &Path) -> Result<String, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| sound_name(n))
        .ok_or("不支持此音频格式")?;
    if !path.is_file() {
        return Err("请选择音频文件".into());
    }
    let bytes = read(path)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (stem, ext) = name.rsplit_once('.').unwrap();
    let mut dest = name.to_owned();
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    temp.write_all(&bytes).map_err(|e| e.to_string())?;
    if audio::open(temp.path())?.next().is_none() {
        return Err("无法播放此音频文件".into());
    }
    for n in 2.. {
        let target = dir.join(&dest);
        match temp.persist_noclobber(&target) {
            Ok(_) => return Ok(dest),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                temp = e.file;
                if target.symlink_metadata().is_ok_and(|m| m.is_file())
                    && read(&target).is_ok_and(|v| v == bytes)
                {
                    return Ok(dest);
                }
                dest = format!("{stem} {n}.{ext}");
            }
            Err(e) => return Err(e.error.to_string()),
        }
    }
    unreachable!()
}

pub fn waveform(file: &str) -> Result<Vec<f32>, String> {
    let path = root("Sounds")?.join(file);
    if !sound_name(file) || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("提示音不存在".into());
    }
    audio::waveform(&path)
}

pub fn media(request: Value) -> Result<Value, String> {
    let op = request[0].as_str().ok_or("无效的素材操作")?;
    if !matches!(
        op,
        "animation-files"
            | "animation-rename"
            | "animation-delete"
            | "list"
            | "rename"
            | "delete"
            | "reveal"
            | "trim"
    ) {
        return platform::native_media(request);
    }
    let animation = op.starts_with("animation-");
    if animation && !platform::desktop().custom_movies() {
        return if op == "animation-files" {
            Ok(json!({"custom":[], "names":{}}))
        } else {
            Err("当前桌面不支持自定义 MOV".into())
        };
    }
    let dir = root(if animation { "Effects" } else { "Sounds" })?;
    let files: Vec<String> = if animation {
        serde_json::from_value(platform::native_media(json!(["animation-files"]))?["custom"].take())
            .map_err(|e| e.to_string())?
    } else {
        sounds(&dir)?
    };
    let file = request[1].as_str().unwrap_or("");
    let listing = matches!(op, "list" | "animation-files");
    if !listing && !files.iter().any(|name| name == file) {
        return Err("素材不存在".into());
    }
    let path = dir.join(file);
    if op == "reveal" {
        return platform::reveal(&path).map(|_| json!(true));
    }
    let mut catalog = Catalog::open(&dir, &files)?;
    if listing {
        let mut result = json!({"custom":files,"names":{},"durations":{},"clips":{}});
        if !animation {
            result["system"] = json!(sounds(&platform::system_sounds()?)?);
        }
        for file in &files {
            result["names"][file] = json!(catalog.name(file));
            if !animation
                && request[1] == true
                && let Ok(duration) = audio::duration(&dir.join(file))
            {
                result["durations"][file] = json!(duration);
                result["clips"][file] = json!(catalog.clip(file, duration));
            }
        }
        return Ok(result);
    }
    match op {
        "rename" | "animation-rename" => {
            catalog.rename(&files, file, request[2].as_str().unwrap_or(""))?
        }
        "trim" => catalog.trim(
            file,
            serde_json::from_value(request[2].clone()).map_err(|_| "请检查裁剪起止时间")?,
            audio::duration(&path)?,
        )?,
        "delete" | "animation-delete" => {
            trash::delete(&path).map_err(|e| e.to_string())?;
            catalog.remove(file)?;
        }
        _ => return Err("无效的素材操作".into()),
    }
    Ok(json!(true))
}
#[cfg(test)]
mod tests;
