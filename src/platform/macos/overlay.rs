use objc2::MainThreadMarker;
use objc2_app_kit::*;
use objc2_foundation::{NSNumber, ns_string};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub fn panel_appearance(mode: i32) {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
    let appearance = match mode {
        0 => None,
        1 => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }),
        _ => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }),
    };
    app.setAppearance(appearance.as_deref());
}
pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}
fn screen(id: u32) -> Option<objc2::rc::Retained<NSScreen>> {
    NSScreen::screens(MainThreadMarker::new()?)
        .iter()
        .find(|screen| {
            screen
                .deviceDescription()
                .objectForKey(ns_string!("NSScreenNumber"))
                .and_then(|n| n.downcast::<NSNumber>().ok())
                .is_some_and(|n| n.unsignedIntValue() == id)
        })
}
pub fn cursor_display(id: u32) -> bool {
    screen(id).is_some_and(|s| {
        let f = s.frame();
        let p = NSEvent::mouseLocation();
        (f.origin.x..f.origin.x + f.size.width).contains(&p.x)
            && (f.origin.y..f.origin.y + f.size.height).contains(&p.y)
    })
}

pub fn show_overlay(w: &gpui::Window, id: u32) -> Result<(), String> {
    let screen = screen(id).ok_or("显示器已断开")?;
    let handle = HasWindowHandle::window_handle(w).map_err(|e| e.to_string())?;
    let RawWindowHandle::AppKit(view) = handle.as_raw() else {
        return Err("无法获取 AppKit 视图".into());
    };
    // The GPUI handle borrows this NSView for the duration of this main-thread call.
    let view = unsafe { view.ns_view.cast::<NSView>().as_ref() };
    let window = view.window().ok_or("无法获取透明窗口")?;
    window.setIgnoresMouseEvents(true);
    window.setHasShadow(false);
    window.setHidesOnDeactivate(false);
    window.setLevel(NSStatusWindowLevel + 1);
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    use NSWindowCollectionBehavior as Behavior;
    window.setCollectionBehavior(
        Behavior::CanJoinAllSpaces | Behavior::FullScreenAuxiliary | Behavior::IgnoresCycle,
    );
    window.setFrame_display(screen.frame(), false);
    window.orderFrontRegardless();
    Ok(())
}
pub fn hide_overlay(w: &mut gpui::Window) {
    w.remove_window();
}
