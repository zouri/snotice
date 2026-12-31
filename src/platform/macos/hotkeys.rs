use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use std::{cell::RefCell, collections::HashMap, ffi::c_void, ptr::null_mut};

type Handle = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct HotKeyId {
    signature: u32,
    tag: u32,
}
#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}
const SIGNATURE: u32 = u32::from_be_bytes(*b"SNtc");

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Handle;
    fn InstallEventHandler(
        target: Handle,
        callback: unsafe extern "C" fn(Handle, Handle, Handle) -> i32,
        count: u32,
        types: *const EventType,
        context: Handle,
        handler: *mut Handle,
    ) -> i32;
    fn GetEventParameter(
        event: Handle,
        name: u32,
        kind: u32,
        actual: *mut u32,
        len: usize,
        size: *mut usize,
        data: *mut HotKeyId,
    ) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: HotKeyId,
        target: Handle,
        options: u32,
        out: *mut Handle,
    ) -> i32;
    fn UnregisterEventHotKey(key: Handle) -> i32;
}

unsafe extern "C" fn pressed(_: Handle, event: Handle, _: Handle) -> i32 {
    let mut id = HotKeyId::default();
    let status = unsafe {
        GetEventParameter(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            null_mut(),
            size_of::<HotKeyId>(),
            null_mut(),
            &mut id,
        )
    };
    if status != 0 || id.signature != SIGNATURE {
        return -9874; // eventNotHandledErr
    }
    crate::command(id.tag as i32);
    0
}

// Only the resident main queue owns the Carbon handler and registration handles.
fn register(_: MainThreadMarker, tag: u32, enable: bool) -> bool {
    thread_local! {
        static KEYS: RefCell<Option<HashMap<u32, Handle>>> = const { RefCell::new(None) };
    }
    KEYS.with_borrow_mut(|state| {
        let target = unsafe { GetApplicationEventTarget() };
        if state.is_none() {
            if !enable {
                return true;
            }
            let event = EventType {
                class: u32::from_be_bytes(*b"keyb"),
                kind: 5,
            };
            if unsafe { InstallEventHandler(target, pressed, 1, &event, null_mut(), null_mut()) }
                != 0
            {
                return false;
            }
        }
        let keys = state.get_or_insert_default();
        if let Some(&key) = keys.get(&tag) {
            if enable {
                return true;
            }
            if unsafe { UnregisterEventHotKey(key) } != 0 {
                return false;
            }
            keys.remove(&tag);
        } else if enable {
            let mut key = null_mut();
            let id = HotKeyId {
                signature: SIGNATURE,
                tag,
            };
            if unsafe { RegisterEventHotKey(tag & 255, tag & !255, id, target, 1, &mut key) } != 0 {
                return false;
            }
            keys.insert(tag, key);
        }
        true
    })
}

pub fn set_hotkey(tag: i32, enable: bool) -> bool {
    if let Some(mtm) = MainThreadMarker::new() {
        return register(mtm, tag as u32, enable);
    }
    let mut ok = false;
    DispatchQueue::main().exec_sync(|| {
        ok = register(MainThreadMarker::new().unwrap(), tag as u32, enable);
    });
    ok
}
