use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

fn hwnd(window: &gpui::Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

// GPUI 0.2.2 uses the EnumDisplayMonitors index as the Windows DisplayId.
// Use the monitor's physical rectangle, not scaled coordinates from another display.
fn monitor(index: u32) -> Option<HMONITOR> {
    unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        let monitors = unsafe { &mut *(data as *mut Vec<HMONITOR>) };
        monitors.push(handle);
        1
    }
    let mut monitors = Vec::<HMONITOR>::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect),
            (&raw mut monitors) as LPARAM,
        );
    }
    monitors.get(index as usize).copied()
}
pub fn cursor_display(id: u32) -> bool {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p) != 0
            && monitor(id) == Some(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY))
    }
}

pub fn show_overlay(window: &gpui::Window, id: u32) -> Result<(), String> {
    let handle = hwnd(window).ok_or("无法获取窗口")?;
    let monitor = monitor(id).ok_or("显示器已断开")?;
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err("无法获取屏幕尺寸".into());
        }
        let bounds = info.rcMonitor;
        let styles = GetWindowLongW(handle, GWL_EXSTYLE) as u32;
        if styles & WS_EX_NOREDIRECTIONBITMAP == 0 {
            return Err("透明浮窗需要 DirectComposition".into());
        }
        SetWindowLongW(handle, GWL_STYLE, WS_POPUP as i32);
        SetWindowLongW(
            handle,
            GWL_EXSTYLE,
            (styles | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED)
                as i32,
        );
        if SetLayeredWindowAttributes(handle, 0, 255, LWA_ALPHA) == 0
            || SetWindowPos(
                handle,
                HWND_TOPMOST,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            ) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    Ok(())
}

pub fn hide_overlay(window: &mut gpui::Window) {
    // Closing GPUI's last HWND exits the resident message loop. Release the
    // full-size swap chain while retaining a hidden popup for the next request.
    if let Some(handle) = hwnd(window) {
        unsafe {
            SetWindowPos(
                handle,
                HWND_NOTOPMOST,
                0,
                0,
                1,
                1,
                SWP_NOACTIVATE | SWP_HIDEWINDOW | SWP_NOMOVE,
            );
        }
    }
}
