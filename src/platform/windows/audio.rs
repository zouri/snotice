use super::super::MediaKind;
use serde_json::Value;
use std::path::{Path, PathBuf};
use windows_sys::Win32::UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::GetActiveWindow};

pub const DEFAULT_TONE: &str = "system:Windows Notify System Generic.wav";
pub fn system_sounds() -> Result<PathBuf, String> {
    Ok(PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到系统目录")?).join("Media"))
}

pub fn native_media(request: Value) -> Result<Value, String> {
    match request[0].as_str() {
        Some("animation-files") => Ok(serde_json::json!({"custom":[]})),
        Some("animation-info")
            if request[1]
                .as_str()
                .and_then(crate::effects::movie::builtin)
                .is_some() =>
        {
            Ok(Value::from("4.0 秒 · 600 × 500 · WebP"))
        }
        Some("animation-credits") => {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MB_OK, MessageBoxW};
            let credits: Vec<_> = include_str!("../../../assets/effects/CREDITS.txt")
                .encode_utf16()
                .chain([0])
                .collect();
            unsafe {
                MessageBoxW(
                    GetActiveWindow(),
                    credits.as_ptr(),
                    windows_sys::w!("SNotice"),
                    MB_OK,
                );
            }
            Ok(Value::Null)
        }
        _ => Err("Windows 暂不支持此素材操作".into()),
    }
}
pub fn reveal(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("explorer.exe")
        .raw_arg("/select,")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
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
    let filter: Vec<u16> = "音频\0*.wav;*.wave;*.aiff;*.aif;*.flac;*.mp3;*.ogg;*.oga;*.m4a\0\0"
        .encode_utf16()
        .collect();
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
            let _ = tx.try_send(match crate::media::import(&path) {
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
