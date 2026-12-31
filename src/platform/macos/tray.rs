use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject, sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSSize, NSString, ns_string,
};
use std::cell::OnceCell;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name="SNoticeMenuTarget"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}
    unsafe impl NSMenuDelegate for Target {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            for (tag, on, off) in [(14, "暂停接收", "恢复接收"), (15, "静音", "恢复声音")] {
                if let Some(item) = menu.itemWithTag(tag) {
                    let enabled = crate::platform::tray_state(tag as i32) != 0;
                    item.setTitle(&NSString::from_str(if enabled { on } else { off }));
                }
            }
        }
    }
    impl Target {
        #[unsafe(method(selectItem:))]
        fn select(&self, item: &NSMenuItem) {
            crate::command(item.tag() as i32);
        }
        #[unsafe(method(resetSurfaces:))]
        fn reset(&self, _note: &NSNotification) {
            crate::effects::reset();
        }
    }
);

// AppKit keeps weak references to the menu delegate and action target.
struct Tray {
    status: Retained<NSStatusItem>,
    _target: Retained<Target>,
}
thread_local! {
    static TRAY: OnceCell<Tray> = const { OnceCell::new() };
}

pub fn install() -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("菜单栏必须在主线程创建")?;
    NSApplication::sharedApplication(mtm)
        .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
    let workspace = NSWorkspace::sharedWorkspace();
    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            &target,
            sel!(resetSurfaces:),
            Some(NSApplicationDidChangeScreenParametersNotification),
            None,
        );
        workspace
            .notificationCenter()
            .addObserver_selector_name_object(
                &target,
                sel!(resetSurfaces:),
                Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
            );
    }
    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status.button(mtm)
        && let Some(icon) = NSImage::imageNamed(ns_string!("menubar"))
    {
        icon.setTemplate(true);
        icon.setSize(NSSize::new(18., 18.));
        button.setImage(Some(&icon));
        button.setImagePosition(NSCellImagePosition::ImageLeading);
    }
    let menu = NSMenu::new(mtm);
    menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    for (tag, title) in [
        (1, "打开主界面"),
        (0, ""),
        (14, "暂停接收"),
        (15, "静音"),
        (0, ""),
        (19, "退出 SNotice"),
    ] {
        if tag == 0 {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        }
        unsafe {
            let item = menu.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str(title),
                Some(sel!(selectItem:)),
                ns_string!(""),
            );
            item.setTag(tag);
            item.setTarget(Some(&target));
        }
    }
    status.setMenu(Some(&menu));
    TRAY.with(|cell| {
        cell.set(Tray {
            status,
            _target: target,
        })
    })
    .map_err(|_| "菜单栏已创建".into())
}

pub fn refresh_tray() {
    let mtm = MainThreadMarker::new().expect("tray main thread");
    TRAY.with(|cell| {
        let Some(button) = cell.get().and_then(|t| t.status.button(mtm)) else {
            return;
        };
        let paused = crate::platform::tray_state(14) == 0;
        button.setTitle(&NSString::from_str(
            match (button.image().is_some(), paused) {
                (true, true) => "Ⅱ",
                (true, false) => "",
                (false, true) => "SN Ⅱ",
                (false, false) => "SN",
            },
        ));
        button.setToolTip(Some(&NSString::from_str(if paused {
            "SNotice · 已暂停接收"
        } else {
            "SNotice"
        })));
    });
}
