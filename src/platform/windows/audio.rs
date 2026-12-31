use super::super::MediaKind;
use rodio::{Decoder, OutputStream, Sink, Source};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use windows_sys::Win32::UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::GetActiveWindow};

pub const DEFAULT_TONE: &str = "system:Windows Notify System Generic.wav";
const LIMIT: u64 = 20 * 1024 * 1024;

fn directory(kind: &str) -> Option<PathBuf> {
    match kind {
        "system" => Some(PathBuf::from(std::env::var_os("SystemRoot")?).join("Media")),
        "custom" => Some(dirs::data_local_dir()?.join("net.zouri.snotice/Sounds")),
        _ => None,
    }
}

fn wav(file: &str) -> bool {
    !file.starts_with('.')
        && !file.contains(['/', '\\', ':', '\0'])
        && file.to_ascii_lowercase().ends_with(".wav")
}
fn files(kind: &str) -> Vec<String> {
    let mut list = directory(kind)
        .and_then(|p| fs::read_dir(p).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| wav(name))
        .collect::<Vec<_>>();
    list.sort();
    list
}

pub fn media(request: Value) -> Result<Value, String> {
    if request[0] != "list" {
        return Err("Windows 暂不支持此素材操作".into());
    }
    let custom = files("custom");
    let names = custom
        .iter()
        .map(|f| (f.clone(), json!(f)))
        .collect::<serde_json::Map<_, _>>();
    Ok(json!({"custom":custom,"system":files("system"),"names":names}))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("音频文件不能超过 20 MB".into());
    }
    Ok(bytes)
}

fn import(path: &Path) -> Result<String, String> {
    let file = path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| wav(s))
        .ok_or("请选择 WAV 文件")?;
    let bytes: Arc<[u8]> = read(path)?.into();
    Decoder::new_wav(Cursor::new(bytes.clone())).map_err(|_| "无效的 WAV 文件")?;
    let root = directory("custom").ok_or("找不到应用数据目录")?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let dest = root.join(file);
    let mut out = fs::File::create_new(&dest).map_err(|e| e.to_string())?;
    if let Err(e) = out.write_all(&bytes) {
        drop(out);
        let _ = fs::remove_file(dest);
        return Err(e.to_string());
    }
    Ok(file.into())
}

pub fn pick(
    kind: MediaKind,
    _replacement: Option<&str>,
) -> async_channel::Receiver<(bool, String)> {
    let (tx, rx) = async_channel::bounded(1);
    if kind != MediaKind::Sounds {
        let _ = tx.try_send((false, "Windows 暂不支持动画导入".into()));
        return rx;
    }
    let mut path = vec![0u16; 32768];
    let filter: Vec<u16> = "WAV 音频\0*.wav\0\0".encode_utf16().collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: unsafe { GetActiveWindow() },
        lpstrFilter: filter.as_ptr(),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } != 0 {
        use std::os::windows::ffi::OsStringExt;
        let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        let path = PathBuf::from(std::ffi::OsString::from_wide(&path[..end]));
        std::thread::spawn(move || {
            let _ = tx.try_send(match import(&path) {
                Ok(file) => (true, file),
                Err(e) => (false, e),
            });
        });
    } else {
        let error = unsafe { CommDlgExtendedError() };
        if error != 0 {
            let _ = tx.try_send((false, format!("无法打开文件选择器：{error}")));
        }
    }
    rx
}

static PREVIEW: Mutex<Option<Arc<Sink>>> = Mutex::new(None);
pub fn stop_tone() {
    if let Some(sink) = PREVIEW.lock().unwrap().take() {
        sink.stop();
    }
}
pub fn tone_position(seconds: f64) -> f64 {
    let preview = PREVIEW.lock().unwrap();
    let Some(sink) = preview.as_ref().filter(|s| !s.empty()) else {
        return -1.;
    };
    if seconds >= 0.
        && let Ok(pos) = Duration::try_from_secs_f64(seconds)
    {
        let _ = sink.try_seek(pos);
    }
    sink.get_pos().as_secs_f64()
}

pub fn play(id: &str, volume: f64, preview: bool) -> Result<f64, String> {
    static ACTIVE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    let permit = ACTIVE.try_acquire().map_err(|_| "正在播放的提示音过多")?;
    let (kind, file) = id.split_once(':').ok_or("提示音无效")?;
    let dir = directory(kind).ok_or("找不到音频目录")?;
    if !wav(file) || !files(kind).iter().any(|v| v == file) {
        return Err("提示音不存在".into());
    }
    let source =
        Decoder::new_wav(Cursor::new(read(&dir.join(file))?)).map_err(|e| e.to_string())?;
    let duration = source.total_duration().ok_or("音频时长无效")?.as_secs_f64();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    // Keep the output stream on its owning thread until playback finishes.
    std::thread::spawn(move || {
        let _permit = permit;
        let Ok((_stream, handle)) = OutputStream::try_default() else {
            return;
        };
        let Ok(sink) = Sink::try_new(&handle) else {
            return;
        };
        sink.set_volume(volume.clamp(0., 1.) as f32);
        sink.append(source);
        let sink = Arc::new(sink);
        if tx.send(sink.clone()).is_ok() {
            sink.sleep_until_end();
        }
    });
    let sink = rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "无法打开音频设备")?;
    if preview && let Some(old) = PREVIEW.lock().unwrap().replace(sink) {
        old.stop();
    }
    Ok(duration)
}

pub fn preview_tone(id: &str, volume: f64, start: f64, end: f64) -> f64 {
    if start >= 0. || end >= 0. {
        return -1.;
    }
    play(id, volume, true).unwrap_or(-1.)
}

#[test]
fn reject_non_library_names() {
    for name in [
        "../x.wav",
        r"..\x.wav",
        "C:other.wav",
        "a.wav:stream.wav",
        ".x.wav",
        "a.aiff",
    ] {
        assert!(!wav(name));
    }
    assert!(wav("完成.WAV"));
}
