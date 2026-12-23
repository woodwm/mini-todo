#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>

extern void hz_request_capture(void);
extern void hz_capture_save(const char *, int64_t);

// A nonactivating panel takes keyboard focus without bringing the planner
// forward or moving the user out of another app's full-screen Space.
@interface HZCapture : NSPanel <NSTextFieldDelegate>
@property(nonatomic, strong) NSTextField *field;
@property(nonatomic, strong) NSTextField *status;
@property(nonatomic, strong) NSPopUpButton *boards;
@property(nonatomic, strong) NSButton *saveButton;
@property(nonatomic, strong) NSButton *cancelButton;
@property(nonatomic) BOOL saving;
@end

static HZCapture *panel;

@implementation HZCapture
- (instancetype)init {
    self = [super initWithContentRect:NSMakeRect(0, 0, 480, 146)
                            styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskNonactivatingPanel
                              backing:NSBackingStoreBuffered defer:NO];
    if (!self) return nil;
    self.releasedWhenClosed = NO;
    self.floatingPanel = YES;
    self.level = NSFloatingWindowLevel;
    self.hidesOnDeactivate = NO;
    self.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                              NSWindowCollectionBehaviorFullScreenAuxiliary;
    _field = [[NSTextField alloc] initWithFrame:NSMakeRect(18, 94, 444, 32)];
    _field.font = [NSFont systemFontOfSize:17];
    _field.placeholderString = @"Task title or #tag";
    _field.bezelStyle = NSTextFieldRoundedBezel;
    _field.usesSingleLineMode = YES;
    _field.delegate = self;
    _field.target = self;
    _field.action = @selector(submit:);
    _status = [NSTextField labelWithString:@""];
    _status.frame = NSMakeRect(20, 64, 440, 19);
    _status.font = [NSFont systemFontOfSize:12];
    _boards = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(14, 16, 258, 28) pullsDown:NO];
    _boards.accessibilityLabel = @"Board";
    _cancelButton = [NSButton buttonWithTitle:@"Cancel" target:self action:@selector(cancelOperation:)];
    _cancelButton.frame = NSMakeRect(284, 12, 88, 34);
    _cancelButton.keyEquivalent = @"\e";
    _saveButton = [NSButton buttonWithTitle:@"Add" target:self action:@selector(submit:)];
    _saveButton.frame = NSMakeRect(372, 12, 94, 34);
    _saveButton.keyEquivalent = @"\r";
    for (NSView *view in @[_field, _status, _boards, _cancelButton, _saveButton]) {
        [self.contentView addSubview:view];
    }
    self.initialFirstResponder = _field;
    return self;
}

- (void)setSaving:(BOOL)value {
    _saving = value;
    self.field.enabled = self.boards.enabled = self.saveButton.enabled = self.cancelButton.enabled = !value;
}

- (void)submit:(id)sender {
    if (self.saving) return;
    NSString *title = [self.field.stringValue stringByTrimmingCharactersInSet:
                       NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (!title.length) {
        [self makeFirstResponder:self.field];
        return;
    }
    self.saving = YES;
    hz_capture_save(title.UTF8String, self.boards.selectedTag);
}

- (void)cancelOperation:(id)sender {
    if (self.saving) return;
    [self orderOut:nil];
    self.field.stringValue = @"";
    [self.boards selectItemAtIndex:0];
}

- (BOOL)control:(NSControl *)control textView:(NSTextView *)textView
    doCommandBySelector:(SEL)command {
    if (command != @selector(cancelOperation:)) return NO;
    [self cancelOperation:nil];
    return YES;
}

- (BOOL)performKeyEquivalent:(NSEvent *)event {
    NSEventModifierFlags flags = event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask;
    if ([event.charactersIgnoringModifiers.lowercaseString isEqual:@"z"] &&
        (flags == NSEventModifierFlagCommand || flags == (NSEventModifierFlagCommand | NSEventModifierFlagShift))) {
        // NSTextView has no undo: selector. Never let a capture shortcut undo a board edit.
        NSUndoManager *history = self.field.currentEditor.undoManager;
        if (flags & NSEventModifierFlagShift) {
            if (history.canRedo) [history redo];
        } else if (history.canUndo) {
            [history undo];
        }
        return YES;
    }
    if (flags == NSEventModifierFlagCommand) {
        NSString *key = event.charactersIgnoringModifiers;
        if ([key isEqual:@"w"]) {
            [self cancelOperation:nil];
            return YES;
        }
        // The nonactivating panel can be key while another app owns the menu bar.
        // Keep edits local to the field, including when the planner has undo history.
        NSDictionary *actions = @{@"a":@"selectAll:", @"x":@"cut:", @"c":@"copy:", @"v":@"paste:"};
        if (actions[key] && self.field.currentEditor) {
            return [NSApp sendAction:NSSelectorFromString(actions[key]) to:self.field.currentEditor from:self];
        }
    }
    return [super performKeyEquivalent:event];
}
@end

void hz_capture_begin(bool demo) {
    if (!panel) panel = [HZCapture new];
    panel.title = demo ? @"Quick Capture — Bearing Demo" : @"Quick Capture — Bearing";
    if (panel.visible) return;
    [panel.boards removeAllItems];
    [panel.boards addItemWithTitle:@"No board"];
    panel.boards.lastItem.tag = 0;
    panel.status.toolTip = nil;
    panel.status.textColor = NSColor.secondaryLabelColor;
    panel.status.stringValue = @"No board saves to Backlog  ·  Return to add  ·  Esc to cancel";
}

void hz_capture_board(int64_t identifier, const char *name) {
    if (panel.visible) return;
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:@(name) action:nil keyEquivalent:@""];
    item.tag = identifier;
    [panel.boards.menu addItem:item];
}

void hz_capture_show(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!panel.visible) {
            NSScreen *screen = NSScreen.mainScreen;
            for (NSScreen *candidate in NSScreen.screens) {
                if (NSPointInRect(NSEvent.mouseLocation, candidate.frame)) screen = candidate;
            }
            NSRect area = screen.visibleFrame;
            [panel setFrameOrigin:NSMakePoint(NSMidX(area) - panel.frame.size.width / 2,
                                               NSMidY(area) - panel.frame.size.height / 2)];
        }
        [panel makeKeyAndOrderFront:nil];
        [panel makeFirstResponder:panel.field];
    });
}

void hz_capture_finish(const char *error) {
    NSString *message = error ? @(error) : nil;
    dispatch_async(dispatch_get_main_queue(), ^{
        panel.saving = NO;
        if (!message) {
            [panel cancelOperation:nil];
        } else {
            panel.status.textColor = NSColor.systemRedColor;
            panel.status.stringValue = message;
            panel.status.toolTip = message;
            [panel makeFirstResponder:panel.field];
        }
    });
}

// Register just the chosen combination. No keyboard monitoring is needed.
static OSStatus pressed(EventHandlerCallRef next, EventRef event, void *unused) {
    (void)next;
    (void)unused;
    EventHotKeyID key;
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID,
                          NULL, sizeof key, NULL, &key) != noErr || key.signature != 'Hzon')
        return eventNotHandledErr;
    hz_request_capture();
    return noErr;
}

static EventHandlerRef handler;
static EventHotKeyRef key;
static int active = -1;

// Called on the app thread. Shutting down must not change the saved shortcut.
void hz_capture_stop(void) {
    if (key) UnregisterEventHotKey(key);
    if (handler) RemoveEventHandler(handler);
    key = NULL;
    handler = NULL;
    active = -1;
    [panel orderOut:nil];
    panel = nil;
}

int hz_shortcut(int choice) {
    NSString *pref = @"HorizonsCaptureShortcut";
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    BOOL startup = choice == -1;
    if (startup) choice = (int)[defaults integerForKey:pref];
    if (choice == active) return active;
    EventHotKeyRef replacement = NULL;
    if (choice != 2) {
        EventTypeSpec spec = { kEventClassKeyboard, kEventHotKeyPressed };
        EventHotKeyID identifier = { 'Hzon', (UInt32)choice };
        UInt32 modifiers = optionKey | (choice == 1 ? controlKey : 0);
        if ((!handler && InstallApplicationEventHandler(pressed, 1, &spec, NULL, &handler) != noErr) ||
            RegisterEventHotKey(kVK_Space, modifiers, identifier, GetApplicationEventTarget(),
                                0, &replacement) != noErr) {
            if (!startup) dispatch_async(dispatch_get_main_queue(), ^{
                NSAlert *alert = [NSAlert new];
                alert.messageText = @"Shortcut unavailable";
                alert.informativeText = @"Choose another combination in Bearing → Settings → Quick Capture.";
                [alert runModal];
            });
            return active;
        }
    }
    if (key) UnregisterEventHotKey(key);
    key = replacement;
    active = choice;
    if (!startup) [defaults setInteger:choice forKey:pref];
    return active;
}
