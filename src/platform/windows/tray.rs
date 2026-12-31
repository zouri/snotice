use serde_json::Value;
use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicPtr, AtomicU32, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

static WINDOW: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());
static RESTART: AtomicU32 = AtomicU32::new(0);
const TRAY: u32 = WM_APP + 1;
const HOTKEY: u32 = WM_APP + 2;

fn wide(text: &str, buf: &mut [u16]) {
    let mut pos = 0;
    for ch in text.chars().take_while(|c| *c != '\0') {
        if pos + ch.len_utf16() >= buf.len() {
            break;
        }
        pos += ch.encode_utf16(&mut buf[pos..]).len();
    }
    buf[pos] = 0;
}

fn icon(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

fn add(hwnd: HWND) -> bool {
    let mut n = icon(hwnd);
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.uCallbackMessage = TRAY;
    wide("SNotice", &mut n.szTip);
    let png = include_bytes!("../../../assets/icons/app.png");
    unsafe {
        let h = CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x30000, 32, 32, 0);
        n.hIcon = if h.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            h
        };
        let added = Shell_NotifyIconW(NIM_ADD, &n) != 0;
        if !h.is_null() {
            DestroyIcon(h);
        }
        added
    }
}

pub fn install() -> Result<(), String> {
    // A hidden top-level window shares GPUI's message pump and receives Explorer restarts.
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("SNoticeTray"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let hwnd = CreateWindowExW(
            0,
            class.lpszClassName,
            w!("SNotice"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if !add(hwnd) {
            DestroyWindow(hwnd);
            return Err("无法创建系统托盘".into());
        }
        RESTART.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Release,
        );
        WINDOW.store(hwnd, Ordering::Release);
    }
    Ok(())
}

pub fn refresh_tray() {
    let mut n = icon(WINDOW.load(Ordering::Acquire));
    n.uFlags = NIF_TIP;
    wide(
        if crate::platform::tray_state(14) == 1 {
            "SNotice"
        } else {
            "SNotice · 已暂停接收"
        },
        &mut n.szTip,
    );
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &n);
    }
}

fn menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (id, title) in [
            (1, "打开主界面"),
            (
                14,
                if crate::platform::tray_state(14) == 1 {
                    "暂停接收"
                } else {
                    "恢复接收"
                },
            ),
            (
                15,
                if crate::platform::tray_state(15) == 1 {
                    "静音"
                } else {
                    "恢复声音"
                },
            ),
            (19, "退出 SNotice"),
        ] {
            let text: Vec<_> = title.encode_utf16().chain([0]).collect();
            AppendMenuW(menu, MF_STRING, id, text.as_ptr());
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        if id != 0 {
            crate::command(id);
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        TRAY => match lp as u32 {
            WM_LBUTTONUP => crate::command(1),
            WM_RBUTTONUP => menu(hwnd),
            _ => {}
        },
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => crate::effects::reset(),
        WM_HOTKEY => crate::command(wp as i32),
        HOTKEY => unsafe {
            return if lp == 0 {
                UnregisterHotKey(hwnd, wp as i32)
            } else {
                RegisterHotKey(
                    hwnd,
                    wp as i32,
                    ((wp >> 8) as u32 & 15) | MOD_NOREPEAT,
                    wp as u32 & 255,
                )
            } as isize;
        },
        WM_DESTROY => unsafe {
            Shell_NotifyIconW(NIM_DELETE, &icon(hwnd));
        },
        m if m != 0 && m == RESTART.load(Ordering::Acquire) => {
            if add(hwnd) {
                refresh_tray();
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    0
}

pub fn set_hotkey(tag: i32, enable: bool) -> bool {
    let hwnd = WINDOW.load(Ordering::Acquire);
    // Registration must run on the window owner, including requests from the IPC thread.
    !hwnd.is_null() && unsafe { SendMessageW(hwnd, HOTKEY, tag as usize, enable as isize) != 0 }
}

pub async fn send(payload: Value) -> i32 {
    if payload["category"] != "" {
        return 501;
    }
    let mut n = icon(WINDOW.load(Ordering::Acquire));
    if n.hWnd.is_null() {
        return 503;
    }
    n.uFlags = NIF_INFO;
    n.dwInfoFlags = NIIF_INFO;
    if payload["showSound"] != true {
        n.dwInfoFlags |= NIIF_NOSOUND;
    }
    wide(
        payload["title"].as_str().unwrap_or("SNotice"),
        &mut n.szInfoTitle,
    );
    wide(
        payload["message"].as_str().unwrap_or_default(),
        &mut n.szInfo,
    );
    if unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) } != 0 {
        200
    } else {
        500
    }
}

#[test]
#[ignore = "temporarily registers Ctrl+Alt+Shift+9 on a dedicated Windows desktop"]
fn isolated_windows_registration() {
    let tag = super::shortcut_tag(snotice_core::Shortcut::parse("Ctrl+Alt+Shift+9").unwrap())
        .unwrap() as usize;
    // A null HWND binds to the calling thread, so this also works on CI without Explorer.
    let register = || unsafe { proc(null_mut(), HOTKEY, tag, 1) != 0 };
    let release = || unsafe { proc(null_mut(), HOTKEY, tag, 0) != 0 };
    std::thread::scope(|scope| {
        assert!(register());
        let conflict = scope.spawn(register).join().unwrap();
        assert!(release());
        assert!(!conflict);
        scope
            .spawn(|| {
                assert!(register());
                assert!(release());
            })
            .join()
            .unwrap();
    });
}

#[test]
fn text_truncates_at_scalar_boundary() {
    let mut buf = [0; 3];
    wide("A𐐀", &mut buf);
    assert_eq!(buf, [65, 0, 0]);
}
