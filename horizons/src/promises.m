#import <AppKit/AppKit.h>

// The wrapper handles promises only. Ordinary file paths still go to GPUI's NSWindow.
extern void hz_drag(void *, int, double, double);
extern void hz_release_events(void *);
extern void *hz_submit(void *, double, double, const char **);
extern void hz_deliver(void *, const char *);
extern void hz_release_transfer(void *);

@interface HZTransfer : NSObject
@property(nonatomic) void *handle;
@end
@implementation HZTransfer
- (void)dealloc { if (_handle) hz_release_transfer(_handle); }
@end

@interface HZPromiseView : NSView <NSDraggingDestination>
@property(nonatomic) void *events;
@property(nonatomic, strong) NSOperationQueue *queue;
@end

@implementation HZPromiseView
- (void)dealloc { hz_release_events(_events); }
- (BOOL)isFlipped { return YES; }

- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)info {
    if (!(info.draggingSourceOperationMask & NSDragOperationCopy)) return NSDragOperationNone;
    NSPoint p = [self convertPoint:info.draggingLocation fromView:nil];
    hz_drag(_events, 0, p.x, p.y);
    return NSDragOperationCopy;
}

- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)info {
    NSPoint p = [self convertPoint:info.draggingLocation fromView:nil];
    hz_drag(_events, 1, p.x, p.y);
    return NSDragOperationCopy;
}

- (void)draggingExited:(id<NSDraggingInfo>)info {
    hz_drag(_events, 2, 0, 0);
}

- (BOOL)prepareForDragOperation:(id<NSDraggingInfo>)info { return YES; }

- (BOOL)performDragOperation:(id<NSDraggingInfo>)info {
    NSArray *files = [info.draggingPasteboard readObjectsForClasses:@[NSFilePromiseReceiver.class] options:nil];
    NSFilePromiseReceiver *file = files.firstObject;
    NSPoint p = [self convertPoint:info.draggingLocation fromView:nil];
    const char *path = NULL;
    HZTransfer *transfer = [HZTransfer new];
    transfer.handle = hz_submit(_events, p.x, p.y, &path);
    if (!transfer.handle || files.count != 1 || file.fileTypes.count > 1) return NO;
    NSURL *dir = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:YES relativeToURL:nil];
    [file receivePromisedFilesAtDestination:dir options:@{} operationQueue:_queue
        reader:^(NSURL *url, NSError *error) {
            hz_deliver(transfer.handle, error ? NULL : url.fileSystemRepresentation);
        }];
    return YES;
}
@end

void hz_install(NSView *view, void *events) {
    NSView *parent = view.superview;
    HZPromiseView *wrapper = [[HZPromiseView alloc] initWithFrame:view.frame];
    wrapper.events = events;
    wrapper.queue = [NSOperationQueue new];
    wrapper.queue.maxConcurrentOperationCount = 1;
    wrapper.autoresizingMask = view.autoresizingMask;
    [wrapper registerForDraggedTypes:NSFilePromiseReceiver.readableDraggedTypes];
    BOOL focused = view.window.firstResponder == view;
    [parent replaceSubview:view with:wrapper];
    view.frame = wrapper.bounds;
    [wrapper addSubview:view];
    if (focused) [view.window makeFirstResponder:view];
}
