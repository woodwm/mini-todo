#import <AppKit/AppKit.h>

// Match command titles only. A submenu (notably the application menu) can
// have the same title as a command, and macOS can insert extra menu items.
static NSMenuItem *findCommand(NSMenu *menu, NSString *title) {
    for (NSMenuItem *item in menu.itemArray) {
        if (item.submenu) {
            NSMenuItem *match = findCommand(item.submenu, title);
            if (match) return match;
        } else if ([item.title isEqualToString:title]) {
            return item;
        }
    }
    return nil;
}

void hz_update_menu_item(const char *oldTitle, const char *newTitle, bool checked) {
    NSMenuItem *item = findCommand(NSApp.mainMenu, @(oldTitle));
    item.title = @(newTitle);
    item.state = checked ? NSControlStateValueOn : NSControlStateValueOff;
}
