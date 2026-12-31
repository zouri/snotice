use super::super::MediaKind;
use image::{Frame, RgbaImage};
use serde_json::Value;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::Weak;

unsafe extern "C" {
    fn snotice_media_request(message: *const c_char) -> *mut c_char;
    fn snotice_media_release(reply: *mut c_char);
    fn snotice_pick_sound(
        context: *mut c_void,
        callback: extern "C" fn(*mut c_void, bool, *const c_char),
    );
    fn animation_import(
        replacement: *const c_char,
        context: *mut c_void,
        callback: extern "C" fn(*mut c_void, bool, *const c_char),
    );
}
pub fn pick(kind: MediaKind, replacement: Option<&str>) -> async_channel::Receiver<(bool, String)> {
    let (tx, rx) = async_channel::bounded::<(bool, String)>(1);
    let context = Box::into_raw(Box::new(tx)).cast();
    match kind {
        MediaKind::Sounds => unsafe { snotice_pick_sound(context, picked_sound) },
        MediaKind::Animations => {
            let Ok(file) = replacement.map(CString::new).transpose() else {
                imported(context, false, c"文件名无效".as_ptr());
                return rx;
            };
            unsafe {
                animation_import(
                    file.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                    context,
                    imported,
                )
            }
        }
    }
    rx
}
type Import = async_channel::Sender<(bool, String)>;
extern "C" fn imported(context: *mut c_void, success: bool, value: *const c_char) {
    // The sheet completes exactly once, including cancellation.
    let tx = unsafe { Box::from_raw(context.cast::<Import>()) };
    if !value.is_null() {
        let message = unsafe { CStr::from_ptr(value) }
            .to_string_lossy()
            .into_owned();
        let _ = tx.try_send((success, message));
    }
}
extern "C" fn picked_sound(context: *mut c_void, success: bool, value: *const c_char) {
    let tx = unsafe { Box::from_raw(context.cast::<Import>()) };
    if !success || value.is_null() {
        return;
    }
    let path = unsafe { CStr::from_ptr(value) }
        .to_string_lossy()
        .into_owned();
    std::thread::spawn(move || {
        let _ = tx.try_send(match crate::media::import(std::path::Path::new(&path)) {
            Ok(name) => (true, name),
            Err(e) => (false, e),
        });
    });
}

pub fn system_sounds() -> Result<std::path::PathBuf, String> {
    Ok("/System/Library/Sounds".into())
}
pub fn reveal(path: &std::path::Path) -> Result<(), String> {
    std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn native_media(message: Value) -> std::result::Result<Value, String> {
    let raw = CString::new(message.to_string()).unwrap();
    let reply = unsafe { snotice_media_request(raw.as_ptr()) };
    if reply.is_null() {
        return Err("无法读取系统资源".into());
    }
    let parsed = unsafe { serde_json::from_slice::<Value>(CStr::from_ptr(reply).to_bytes()) };
    unsafe { snotice_media_release(reply) }
    let mut result = parsed.map_err(|e| e.to_string())?;
    if let Some(e) = result["error"].as_str() {
        return Err(e.into());
    }
    Ok(result["value"].take())
}
unsafe extern "C" {
    fn animation_screen_aspect(cursor: bool) -> f64;
    fn animation_frames(
        id: *const c_char,
        poster: bool,
        context: *mut c_void,
        receive: extern "C" fn(*mut c_void, *const u8, usize, usize) -> bool,
    ) -> f64;
}
pub fn screen_aspect(cursor: bool) -> f32 {
    unsafe { animation_screen_aspect(cursor) as f32 }
}
struct Decoder {
    owner: Weak<str>,
    frames: Vec<Frame>,
}

extern "C" fn receive_frame(
    context: *mut c_void,
    pixels: *const u8,
    width: usize,
    height: usize,
) -> bool {
    // The Swift decoder calls synchronously with a tightly packed BGRA buffer.
    let decoder = unsafe { &mut *context.cast::<Decoder>() };
    if decoder.owner.strong_count() == 0 {
        return false;
    }
    let mut data = unsafe { std::slice::from_raw_parts(pixels, width * height * 4) }.to_vec();
    // GPUI's image shader expects straight alpha rather than Core Graphics' premultiplied colors.
    for pixel in data.as_chunks_mut::<4>().0 {
        let alpha = pixel[3] as u16;
        if (1..255).contains(&alpha) {
            for channel in &mut pixel[..3] {
                *channel = ((*channel as u16 * 255 / alpha).min(255)) as u8;
            }
        }
    }
    let Some(buffer) = RgbaImage::from_raw(width as u32, height as u32, data) else {
        return false;
    };
    decoder.frames.push(Frame::new(buffer));
    true
}

pub fn decode_frames(id: &str, owner: Weak<str>, poster: bool) -> Option<(Vec<Frame>, f64)> {
    let id = CString::new(id).ok()?;
    let mut decoder = Decoder {
        owner,
        frames: Vec::new(),
    };
    let duration = unsafe {
        animation_frames(
            id.as_ptr(),
            poster,
            (&mut decoder as *mut Decoder).cast(),
            receive_frame,
        )
    };
    if duration <= 0.0 {
        return None;
    }
    Some((decoder.frames, duration))
}
