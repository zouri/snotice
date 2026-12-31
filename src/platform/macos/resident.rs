use crate::panel::Panel;
use dispatch2::DispatchQueue;
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate};
use objc2_foundation::{NSNotification, NSObject, NSObjectProtocol};
use std::cell::RefCell;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SNoticeResidentDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _: &NSNotification) {
            autoreleasepool(|_| crate::start_resident());
        }
    }
);

pub fn run_resident() {
    // Drain launch-time autoreleased objects before entering the long-lived loop.
    let (app, delegate) = autoreleasepool(|_| {
        let mtm = MainThreadMarker::new().unwrap();
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
        (app, delegate)
    });
    autoreleasepool(|_| {
        // NSApplication holds only a weak reference to its delegate.
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        app.run();
        app.setDelegate(None);
    });
}

pub fn post_command(tag: i32) {
    // Always enqueue, even from a menu callback, to avoid re-entering Panel.
    DispatchQueue::main().exec_async(move || {
        thread_local! {
            static PANEL: RefCell<Panel> = RefCell::new(Panel::new());
        }
        if PANEL.with_borrow_mut(|panel| crate::resident_command(panel, tag)) {
            NSApplication::sharedApplication(MainThreadMarker::new().unwrap()).terminate(None);
        }
    });
}
