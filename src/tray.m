#import <AppKit/AppKit.h>

extern void command(int tag);
static NSStatusItem *status;
@interface NoticeMenu : NSObject
@end
@implementation NoticeMenu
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
    for (NSString *title in @[@"通知设置…", @"边缘流光", @"弹幕", @"退出 SNotice"]) {
        NSMenuItem *item = [menu addItemWithTitle:title action:@selector(selectItem:) keyEquivalent:@""];
        item.tag = menu.numberOfItems;
        item.target = target;
    }
    NSMenuItem *logs = [menu insertItemWithTitle:@"请求日志…" action:@selector(selectItem:) keyEquivalent:@"" atIndex:3];
    logs.tag = 6;
    logs.target = target;
    status.menu = menu;
}

