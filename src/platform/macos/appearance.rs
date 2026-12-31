use objc2::MainThreadMarker;
use objc2_app_kit::*;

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
