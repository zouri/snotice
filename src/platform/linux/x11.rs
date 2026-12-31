use snotice_core::Shortcut;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        randr::{ConnectionExt as _, NotifyMask},
        shape::{ConnectionExt as _, SK, SO},
        xproto::*,
    },
    rust_connection::RustConnection,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
struct X11 {
    conn: RustConnection,
    screen: usize,
    keys: Mutex<HashMap<(u8, u16), i32>>,
    overlays: Mutex<HashMap<gpui::WindowId, u32>>,
}
static DISPLAY: OnceLock<Arc<X11>> = OnceLock::new();

pub(super) fn init() -> Result<()> {
    let (conn, screen) = x11rb::connect(None)?;
    for root in &conn.setup().roots {
        conn.randr_select_input(root.root, NotifyMask::SCREEN_CHANGE)?
            .check()?;
    }
    let display = Arc::new(X11 {
        conn,
        screen,
        keys: Mutex::default(),
        overlays: Mutex::default(),
    });
    DISPLAY.set(display.clone()).map_err(|_| "X11 已初始化")?;
    std::thread::Builder::new()
        .name("snotice-x11".into())
        .spawn(move || {
            while let Ok(event) = display.conn.wait_for_event() {
                match event {
                    Event::RandrScreenChangeNotify(_) => crate::effects::reset(),
                    Event::KeyPress(key) => {
                        let state = u16::from(key.state) & !LOCKS[3];
                        if let Some(&tag) = display.keys.lock().unwrap().get(&(key.detail, state)) {
                            crate::command(tag)
                        }
                    }
                    _ => {}
                }
            }
        })?;
    Ok(())
}

// X11 Shift, Control, Mod1 and Mod4 masks. Keep tag IDs independent of layout keycodes.
pub fn shortcut_tag(shortcut: Shortcut) -> Option<i32> {
    let [ctrl, alt, shift, meta] = shortcut.modifiers;
    let mask = i32::from(shift) + i32::from(ctrl) * 4 + i32::from(alt) * 8 + i32::from(meta) * 64;
    Some((mask << 8) | shortcut.key as i32)
}
const LOCKS: [u16; 4] = [0, 2, 16, 18]; // Caps Lock and conventional Mod2 Num Lock
impl X11 {
    fn register(&self, tag: i32, enable: bool) -> Result<()> {
        let mut keys = self.keys.lock().unwrap();
        let root = self.conn.setup().roots[self.screen].root;
        if let Some((&(code, mask), _)) = keys.iter().find(|&(_, v)| *v == tag) {
            if !enable {
                for lock in LOCKS {
                    self.conn
                        .ungrab_key(code, root, (mask | lock).into())?
                        .check()?;
                }
                keys.remove(&(code, mask));
            }
            return Ok(());
        }
        if !enable {
            return Ok(());
        }
        let setup = self.conn.setup();
        let first = setup.min_keycode;
        let map = self
            .conn
            .get_keyboard_mapping(first, setup.max_keycode - first + 1)?
            .reply()?;
        let symbol = (tag as u8).to_ascii_lowercase() as u32;
        let offset = map
            .keysyms
            .chunks(map.keysyms_per_keycode as usize)
            .position(|row| row.contains(&symbol))
            .ok_or("找不到按键")?;
        let code = first + offset as u8;
        let mask = (tag >> 8) as u16;
        if keys.contains_key(&(code, mask)) {
            return Err("快捷键冲突".into());
        }
        for (i, lock) in LOCKS.iter().enumerate() {
            if let Err(err) = self
                .conn
                .grab_key(
                    false,
                    root,
                    (mask | lock).into(),
                    code,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )?
                .check()
            {
                for prev in &LOCKS[..i] {
                    self.conn
                        .ungrab_key(code, root, (mask | prev).into())?
                        .check()?;
                }
                return Err(err.into());
            }
        }
        keys.insert((code, mask), tag);
        Ok(())
    }
}
pub fn set_hotkey(tag: i32, enable: bool) -> bool {
    DISPLAY
        .get()
        .is_some_and(|x| x.register(tag, enable).is_ok())
}
pub fn cursor_display(id: u32) -> bool {
    DISPLAY.get().is_some_and(|x| {
        x.conn.setup().roots.get(id as usize).is_some_and(|s| {
            x.conn
                .query_pointer(s.root)
                .ok()
                .and_then(|c| c.reply().ok())
                .is_some_and(|p| p.same_screen)
        })
    })
}
pub fn screen_aspect(cursor: bool) -> f32 {
    // The settings process has no resident X11 event thread.
    if !super::x11() {
        return 16. / 9.;
    }
    static PREVIEW: OnceLock<Option<(RustConnection, usize)>> = OnceLock::new();
    let Some((conn, index)) = PREVIEW.get_or_init(|| x11rb::connect(None).ok()) else {
        return 16. / 9.;
    };
    let roots = &conn.setup().roots;
    let root = roots
        .iter()
        .find(|s| {
            cursor
                && conn
                    .query_pointer(s.root)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .is_some_and(|p| p.same_screen)
        })
        .unwrap_or(&roots[*index]);
    f32::from(root.width_in_pixels) / f32::from(root.height_in_pixels.max(1))
}
fn xid(w: &mut gpui::Window) -> Result<u32> {
    let display = DISPLAY.get().ok_or("X11 未初始化")?;
    let key = w.window_handle().window_id();
    let mut overlays = display.overlays.lock().unwrap();
    if let Some(&win) = overlays.get(&key) {
        return Ok(win);
    }
    // GPUI 0.2.2's X11Window::window_handle panics. Identify this popup once
    // through its synchronously updated WM_NAME and verify the owner PID.
    let c = &display.conn;
    let marker = format!("SNotice-{}", uuid::Uuid::new_v4());
    w.set_window_title(&marker);
    let pid = c.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
    for screen in &c.setup().roots {
        for win in c
            .query_tree(screen.root)?
            .reply()?
            .children
            .into_iter()
            .rev()
        {
            let Ok(name) = c
                .get_property(false, win, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 16)?
                .reply()
            else {
                continue;
            };
            if name.value == marker.as_bytes()
                && c.get_property(false, win, pid, AtomEnum::CARDINAL, 0, 1)?
                    .reply()?
                    .value32()
                    .and_then(|mut v| v.next())
                    == Some(std::process::id())
            {
                overlays.insert(key, win);
                w.set_window_title("SNotice");
                return Ok(win);
            }
        }
    }
    Err("无法定位 X11 浮窗".into())
}
fn map(w: &mut gpui::Window, id: u32) -> Result<()> {
    let c = &DISPLAY.get().ok_or("X11 未初始化")?.conn;
    let win = xid(w)?;
    c.unmap_window(win)?.check()?;
    let geo = c.get_geometry(win)?.reply()?;
    let selection = c
        .intern_atom(false, format!("_NET_WM_CM_S{id}").as_bytes())?
        .reply()?
        .atom;
    if geo.depth != 32 || c.get_selection_owner(selection)?.reply()?.owner == 0 {
        return Err("透明窗口需要 ARGB 和合成管理器".into());
    }
    let screen = c.setup().roots.get(id as usize).ok_or("显示器已断开")?;
    if geo.root != screen.root {
        return Err("窗口位于其他 X11 屏幕".into());
    }
    let bounds = c.get_geometry(screen.root)?.reply()?;
    c.change_window_attributes(win, &ChangeWindowAttributesAux::new().override_redirect(1))?
        .check()?;
    c.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, win, 0, 0, &[])?
        .check()?;
    c.configure_window(
        win,
        &ConfigureWindowAux::new()
            .x(0)
            .y(0)
            .width(u32::from(bounds.width))
            .height(u32::from(bounds.height))
            .stack_mode(StackMode::ABOVE),
    )?
    .check()?;
    c.map_window(win)?.check()?;
    Ok(())
}
pub fn show_overlay(w: &mut gpui::Window, id: u32) -> std::result::Result<(), String> {
    map(w, id).map_err(|e| e.to_string())
}
pub fn hide_overlay(w: &mut gpui::Window) {
    // GPUI quits the Linux event loop if its last window is destroyed.
    if let (Some(x), Ok(win)) = (DISPLAY.get(), xid(w)) {
        let _ = x.conn.unmap_window(win);
        let _ = x
            .conn
            .configure_window(win, &ConfigureWindowAux::new().width(1u32).height(1u32));
        let _ = x.conn.flush();
    }
}

#[test]
fn shortcut_uses_x11_modifier_masks() {
    assert_eq!(shortcut_tag(Shortcut::parse("⌃⌥N").unwrap()), Some(0x0c4e));
    assert_eq!(shortcut_tag(Shortcut::parse("⇧⌘0").unwrap()), Some(0x4130));
}

#[test]
#[ignore = "requires a private Xvfb display"]
fn isolated_x11_registration() {
    init().unwrap();
    let id = shortcut_tag(Shortcut::parse("⌃⌥N").unwrap()).unwrap();
    assert!(set_hotkey(id, true));
    assert!(set_hotkey(id, true));
    let (conn, screen) = x11rb::connect(None).unwrap();
    let other = X11 {
        conn,
        screen,
        keys: Mutex::default(),
        overlays: Mutex::default(),
    };
    assert!(other.register(id, true).is_err());
    assert!(set_hotkey(id, false));
    other.register(id, true).unwrap();
    other.register(id, false).unwrap();
}
