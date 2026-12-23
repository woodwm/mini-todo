#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>

extern void hz_request_capture(void);
extern void hz_hotkey_pressed(void);
extern void hz_layout_changed(void);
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
    hz_hotkey_pressed();
    return noErr;
}

static EventHandlerRef handler;

// Returns NULL when Carbon refuses. Registration is not exclusive, so success does not
// show that no other app listens to the same keys.
void *hz_hotkey_register(uint16_t code, uint32_t modifiers, uint32_t identifier) {
    EventTypeSpec spec = { kEventClassKeyboard, kEventHotKeyPressed };
    EventHotKeyID name = { 'Hzon', identifier };
    EventHotKeyRef key = NULL;
    if ((!handler && InstallApplicationEventHandler(pressed, 1, &spec, NULL, &handler) != noErr) ||
        RegisterEventHotKey(code, modifiers, name, GetApplicationEventTarget(), 0, &key) != noErr)
        return NULL;
    return key;
}

void hz_hotkey_unregister(void *key) {
    if (key) UnregisterEventHotKey((EventHotKeyRef)key);
}

void hz_hotkey_stop(void) {
    if (handler) RemoveEventHandler(handler);
    handler = NULL;
}

// Called on the app thread. Shutting down must not change the saved shortcut.
void hz_capture_stop(void) {
    [panel orderOut:nil];
    panel = nil;
}

// The letter or digit that a virtual key types on a layout, or 0.
static char typed(TISInputSourceRef source, uint16_t code, uint32_t modifiers) {
    CFDataRef data = source ? TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) : NULL;
    if (!data) return 0;
    UniChar text[4];
    UniCharCount length = 0;
    UInt32 dead = 0;
    if (UCKeyTranslate((const UCKeyboardLayout *)CFDataGetBytePtr(data), code, kUCKeyActionDown,
                       (modifiers >> 8) & 0xff, LMGetKbdType(), kUCKeyTranslateNoDeadKeysMask,
                       &dead, 4, &length, text) != noErr || length != 1 || text[0] > 127 ||
        !isalnum(text[0]))
        return 0;
    return (char)tolower(text[0]);
}

static bool keypad(uint16_t code) {
    return (code >= kVK_ANSI_KeypadDecimal && code <= kVK_ANSI_Keypad9);
}

// How GPUI reads a key: the Command layer when Command is held, because some layouts
// change under it, and otherwise the plain layer. Digits may need Shift, as on AZERTY.
// The Command layer is last so that layouts without Latin letters still have them.
static char key_char(TISInputSourceRef source, uint16_t code, bool command) {
    uint32_t layer = command ? cmdKey : 0;
    char c = typed(source, code, layer);
    if (c) return c;
    c = typed(source, code, layer | shiftKey);
    if (isdigit(c)) return c;
    return typed(source, code, cmdKey);
}

static int find_key(TISInputSourceRef source, char wanted, bool command) {
    for (uint16_t code = 0; code < 128; code++) {
        if (!keypad(code) && key_char(source, code, command) == wanted) return code;
    }
    return -1;
}

// The current layout, then the ASCII-capable one for layouts without that key.
char hz_key_char(uint16_t code, bool command) {
    if (keypad(code)) return 0;
    TISInputSourceRef current = TISCopyCurrentKeyboardLayoutInputSource();
    char c = key_char(current, code, command);
    if (current) CFRelease(current);
    if (c) return c;
    TISInputSourceRef ascii = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
    c = key_char(ascii, code, command);
    if (ascii) CFRelease(ascii);
    return c;
}

int hz_key_code(char wanted, bool command) {
    TISInputSourceRef current = TISCopyCurrentKeyboardLayoutInputSource();
    int code = find_key(current, wanted, command);
    if (current) CFRelease(current);
    if (code >= 0) return code;
    TISInputSourceRef ascii = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
    code = find_key(ascii, wanted, command);
    if (ascii) CFRelease(ascii);
    return code;
}

bool hz_pressed_key(uint16_t *code, uint32_t *modifiers) {
    NSEvent *event = NSApp.currentEvent;
    if (event.type != NSEventTypeKeyDown) return false;
    NSEventModifierFlags flags = event.modifierFlags;
    *code = event.keyCode;
    *modifiers = (flags & NSEventModifierFlagCommand ? cmdKey : 0) |
                 (flags & NSEventModifierFlagShift ? shiftKey : 0) |
                 (flags & NSEventModifierFlagOption ? optionKey : 0) |
                 (flags & NSEventModifierFlagControl ? controlKey : 0);
    return true;
}

// Whether macOS has an enabled system shortcut, such as a screenshot, on these keys.
bool hz_system_shortcut(uint16_t code, uint32_t modifiers) {
    CFArrayRef shortcuts = NULL;
    if (CopySymbolicHotKeys(&shortcuts) != noErr || !shortcuts) return false;
    uint32_t mask = cmdKey | shiftKey | optionKey | controlKey;
    bool used = false;
    for (NSDictionary *shortcut in (__bridge NSArray *)shortcuts) {
        if ([shortcut[(__bridge NSString *)kHISymbolicHotKeyEnabled] boolValue] &&
            [shortcut[(__bridge NSString *)kHISymbolicHotKeyCode] unsignedIntValue] == code &&
            ([shortcut[(__bridge NSString *)kHISymbolicHotKeyModifiers] unsignedIntValue] & mask) == modifiers) {
            used = true;
            break;
        }
    }
    CFRelease(shortcuts);
    return used;
}

static void layout_changed(CFNotificationCenterRef center, void *observer, CFNotificationName name,
                           const void *object, CFDictionaryRef info) {
    (void)center;
    (void)observer;
    (void)name;
    (void)object;
    (void)info;
    hz_layout_changed();
}

void hz_watch_layout(void) {
    CFNotificationCenterAddObserver(CFNotificationCenterGetDistributedCenter(), NULL, layout_changed,
                                    kTISNotifySelectedKeyboardInputSourceChanged, NULL,
                                    CFNotificationSuspensionBehaviorDeliverImmediately);
}

static NSString *const savedChoice = @"HorizonsCaptureShortcut";
static NSString *const savedCustom = @"HorizonsCaptureCustomShortcut";

int64_t hz_saved_shortcut(char *custom, size_t size) {
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    NSString *keys = [defaults stringForKey:savedCustom];
    custom[0] = 0;
    if (keys) [keys getCString:custom maxLength:size encoding:NSUTF8StringEncoding];
    return [defaults integerForKey:savedChoice];
}

void hz_save_shortcut(int number, const char *custom) {
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    if (custom) [defaults setObject:@(custom) forKey:savedCustom];
    [defaults setInteger:number forKey:savedChoice];
}
