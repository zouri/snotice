#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>

extern void command(int tag);

static OSStatus hotkeyPressed(EventHandlerCallRef next, EventRef event, void *context) {
    EventHotKeyID key;
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID,
                          NULL, sizeof(key), NULL, &key) != noErr || key.signature != 'SNtc')
        return eventNotHandledErr;
    command((int)key.id);
    return noErr;
}

// Panel saves arrive on the IPC thread; Carbon registrations belong to the parent main loop.
bool set_hotkey(UInt32 tag, bool enable) {
    if (![NSThread isMainThread]) {
        __block bool ok;
        dispatch_sync(dispatch_get_main_queue(), ^{ ok = set_hotkey(tag, enable); });
        return ok;
    }
    static NSMutableDictionary<NSNumber *, NSValue *> *keys;
    if (!keys) {
        EventTypeSpec type = {kEventClassKeyboard, kEventHotKeyPressed};
        if (InstallApplicationEventHandler(hotkeyPressed, 1, &type, NULL, NULL) != noErr)
            return false;
        keys = [NSMutableDictionary dictionary];
    }
    EventHotKeyRef ref = keys[@(tag)].pointerValue;
    if (!enable) {
        if (ref && UnregisterEventHotKey(ref) != noErr) return false;
        [keys removeObjectForKey:@(tag)];
        return true;
    }
    if (ref) return true;
    EventHotKeyID key = {'SNtc', tag};
    if (RegisterEventHotKey(tag & 255, tag & ~255u, key, GetApplicationEventTarget(),
                            kEventHotKeyExclusive, &ref) != noErr) return false;
    keys[@(tag)] = [NSValue valueWithPointer:ref];
    return true;
}

void panel_appearance(int mode) {
    NSApp.appearance = mode == 0 ? nil : [NSAppearance appearanceNamed:
        mode == 1 ? NSAppearanceNameAqua : NSAppearanceNameDarkAqua];
}
static NSStatusItem *status;
extern int tray_state(int tag);
@interface NoticeMenu : NSObject <NSMenuDelegate>
@end
@implementation NoticeMenu
// Resolve dynamic titles before AppKit measures and positions the menu.
- (void)menuNeedsUpdate:(NSMenu *)menu {
    [menu itemWithTag:14].title = tray_state(14) ? @"暂停全部触发器" : @"恢复接收";
    [menu itemWithTag:15].title = tray_state(15) ? @"静音" : @"恢复声音";
    [menu itemWithTag:1].title = [NSString stringWithFormat:@"我的触发器 (%d)…", tray_state(1)];
}
- (void)selectItem:(NSMenuItem *)item {
    command((int)item.tag);
}
@end
static NoticeMenu *target;

void install(void) {
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    target = [NoticeMenu new];
    status = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
    NSImage *icon = [NSBundle.mainBundle imageForResource:@"menubar"];
    if (icon) {
        icon.template = YES;
        icon.size = NSMakeSize(18, 18);
        status.button.image = icon;
    } else {
        status.button.title = @"SN";
    }
    status.button.toolTip = @"SNotice";
    NSMenu *menu = [NSMenu new];
    menu.delegate = target;
    for (NSArray *entry in @[@[@1,@"我的触发器 (0)…"],@[@6,@"请求日志…"],@[@17,@"通用设置…"],
                            @[],@[@14,@"暂停全部触发器"],@[@15,@"静音"],
                            @[],@[@2,@"边缘流光"],@[@3,@"弹幕"],@[],@[@4,@"退出 SNotice"]]) {
        if (!entry.count) { [menu addItem:NSMenuItem.separatorItem]; continue; }
        NSMenuItem *item = [menu addItemWithTitle:entry[1] action:@selector(selectItem:) keyEquivalent:@""];
        item.tag = [entry[0] integerValue];
        item.target = target;
    }
    status.menu = menu;
}

