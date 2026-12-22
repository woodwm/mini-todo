#import <AppKit/AppKit.h>
#import <EventKit/EventKit.h>
#import <stdatomic.h>

// No contact with GPUI or storage from notification queues. The UI polls one
// counter, and only the UI thread starts and stops observation.
static _Atomic(uint64_t) revision, zoneRevision;
static _Atomic(bool) observing;
static id changeToken, zoneToken, wakeToken;
static EKEventStore *observedStore;
static NSLock *storeLock(void) {
    static NSLock *lock;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ lock = [NSLock new]; });
    return lock;
}

uint64_t hz_calendar_zone_revision(void) { return atomic_load(&zoneRevision); }

uint64_t hz_calendar_revision(void) {
    if (!changeToken) {
        void (^changed)(NSNotification *) = ^(NSNotification *note __unused) { atomic_fetch_add(&revision, 1); };
        NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
        atomic_store(&observing, true);
        changeToken = [center addObserverForName:EKEventStoreChangedNotification object:nil queue:nil usingBlock:changed];
        zoneToken = [center addObserverForName:NSSystemTimeZoneDidChangeNotification object:nil queue:nil
            usingBlock:^(NSNotification *note) {
                atomic_fetch_add(&zoneRevision, 1);
                changed(note);
            }];
        wakeToken = [NSWorkspace.sharedWorkspace.notificationCenter addObserverForName:NSWorkspaceDidWakeNotification object:nil queue:nil usingBlock:changed];
    }
    return atomic_load(&revision);
}

void hz_calendar_stop(void) {
    atomic_store(&observing, false);
    if (changeToken) [NSNotificationCenter.defaultCenter removeObserver:changeToken];
    if (zoneToken) [NSNotificationCenter.defaultCenter removeObserver:zoneToken];
    if (wakeToken) [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:wakeToken];
    changeToken = zoneToken = wakeToken = nil;
    [storeLock() lock];
    observedStore = nil;
    [storeLock() unlock];
    atomic_fetch_add(&revision, 1);
}

// The opt-in pilot intentionally has no publishing or reminder API.
bool hz_calendar_authorized(void) {
    if (@available(macOS 14.0, *)) {
        return [EKEventStore authorizationStatusForEntityType:EKEntityTypeEvent] == EKAuthorizationStatusFullAccess;
    }
    return false;
}

static unsigned sourceColor(EKCalendar *calendar) API_AVAILABLE(macos(14.0)) {
    CGColorRef color = calendar.CGColor;
    NSColor *rgb = color ? [[NSColor colorWithCGColor:color] colorUsingColorSpace:NSColorSpace.sRGBColorSpace] : nil;
    if (!rgb) return 0x747f91;
    return ((unsigned)round(rgb.redComponent * 255) << 16) |
           ((unsigned)round(rgb.greenComponent * 255) << 8) |
           (unsigned)round(rgb.blueComponent * 255);
}

static int minute(NSCalendar *clock, NSDate *date) {
    NSDateComponents *parts = [clock components:NSCalendarUnitHour | NSCalendarUnitMinute fromDate:date];
    return (int)(parts.hour * 60 + parts.minute);
}

static BOOL declined(EKEvent *event) {
    for (EKParticipant *person in event.attendees) {
        if (person.isCurrentUser && person.participantStatus == EKParticipantStatusDeclined) return YES;
    }
    return NO;
}

// The UI supplies the revision captured before the worker was launched.
// Stop advances it, so reconnecting cannot revive an older permission request.
static bool currentRead(uint64_t ticket) {
    return atomic_load(&observing) && ticket == atomic_load(&revision);
}

static NSDictionary *snapshot(EKEventStore *store, int year, int month, int day, int days, bool titles, NSArray *selection, uint64_t ticket)
    API_AVAILABLE(macos(14.0)) {
    NSCalendar *clock = [[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian];
    clock.timeZone = NSTimeZone.localTimeZone;
    NSDate *date = [clock dateWithEra:1 year:year month:month day:day hour:12 minute:0 second:0 nanosecond:0];
    NSDate *lo;
    NSTimeInterval length;
    if (!date || ![clock rangeOfUnit:NSCalendarUnitDay startDate:&lo interval:&length forDate:date]) return nil;
    NSDate *limit = [clock dateByAddingUnit:NSCalendarUnitDay value:days toDate:date options:0];
    if (!limit) return nil;
    limit = [clock startOfDayForDate:limit];
    NSMutableArray *sources = [NSMutableArray array], *chosen = [NSMutableArray array], *events = [NSMutableArray array];
    if (!currentRead(ticket)) return nil;
    NSArray *calendars = [store calendarsForEntityType:EKEntityTypeEvent];
    if (!calendars) return nil;
    for (EKCalendar *calendar in calendars) {
        NSString *key = calendar.calendarIdentifier;
        if (!key.length) continue;
        [sources addObject:@{@"id": key, @"name": calendar.title ?: @"Calendar", @"color": @(sourceColor(calendar))}];
        if ([selection containsObject:key]) [chosen addObject:calendar];
    }
    // EventKit interprets a missing calendar filter as "all calendars".
    if (chosen.count) {
        NSPredicate *query = [store predicateForEventsWithStartDate:lo endDate:limit calendars:chosen];
        if (!currentRead(ticket)) return nil;
        NSArray *matches = [store eventsMatchingPredicate:query];
        if (!matches) return nil;
        NSDateFormatter *formatter = [NSDateFormatter new];
        formatter.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
        formatter.timeZone = clock.timeZone;
        for (int offset = 0; offset < days; ++offset) {
            NSDate *noon = [clock dateByAddingUnit:NSCalendarUnitDay value:offset toDate:date options:0];
            if (![clock rangeOfUnit:NSCalendarUnitDay startDate:&lo interval:&length forDate:noon]) return nil;
            NSDate *hi = [lo dateByAddingTimeInterval:length];
            BOOL transition = length != 86400;
            for (EKEvent *event in matches) {
                if (!currentRead(ticket)) return nil;
                NSDate *a = event.startDate, *b = event.endDate;
                if (!a || !b || [a compare:hi] != NSOrderedAscending || [b compare:lo] != NSOrderedDescending ||
                    [b compare:a] != NSOrderedDescending || event.status == EKEventStatusCanceled || declined(event)) continue;
                NSString *source = event.calendar.calendarIdentifier;
                if (![selection containsObject:source] || !event.calendarItemIdentifier.length) continue;
                BOOL before = [a compare:lo] == NSOrderedAscending;
                BOOL after = [b compare:hi] == NSOrderedDescending;
                int start = before ? 0 : minute(clock,a);
                int end = [b compare:hi] != NSOrderedAscending ? 1440 : minute(clock,b);
                // The existing timeline has one row per wall-clock hour even during a fold.
                if (end <= start) end = MIN(1440, start + MAX(1, (int)ceil([b timeIntervalSinceDate:a]/60)));
                formatter.dateFormat = transition ? @"d MMM HH:mm Z" : (before || after ? @"d MMM HH:mm" : @"HH:mm");
                if (!transition && !before && !after && [b isEqualToDate:hi]) formatter.dateFormat = @"d MMM HH:mm";
                NSString *time = [NSString stringWithFormat:@"%@%@ – %@%@", before ? @"← " : @"",
                    [formatter stringFromDate:a], [formatter stringFromDate:b], after ? @" →" : @""];
                if (event.allDay) {
                    formatter.dateFormat = @"d MMM yyyy";
                    time = [NSString stringWithFormat:@"%@ – %@", [formatter stringFromDate:a],
                        [formatter stringFromDate:[b dateByAddingTimeInterval:-1]]];
                }
                BOOL tentative = event.status == EKEventStatusTentative || event.availability == EKEventAvailabilityTentative;
                BOOL confirmed = event.availability == EKEventAvailabilityBusy || event.availability == EKEventAvailabilityUnavailable;
                if (tentative) time = [time stringByAppendingString:@" · Tentative"];
                else if (event.availability == EKEventAvailabilityFree) time = [time stringByAppendingString:@" · Free"];
                else if (!confirmed) time = [time stringByAppendingString:@" · Availability unknown"];
                if (transition && !event.allDay) time = [time stringByAppendingString:@" · Clock change"];
                NSString *key = [NSString stringWithFormat:@"%lu:%@:%@:%.6f", (unsigned long)source.length, source,
                    event.calendarItemIdentifier, (event.occurrenceDate ?: a).timeIntervalSinceReferenceDate];
                [events addObject:@{@"offset": @(offset), @"title": titles ? (event.title ?: @"") : @"",
                    @"id": key, @"source": source, @"start": @(start), @"end": @(end),
                    @"all_day": @(event.allDay), @"busy": @(confirmed && !tentative && (!transition || event.allDay)), @"time": time}];
            }
        }
    }
    return @{@"sources": sources, @"events": events};
}

// Called exclusively from a worker. Return an owned UTF-8 buffer, never an EventKit object.
char *hz_calendar_read(int year, int month, int day, int days, bool titles, const char *selected, bool request, uint64_t ticket) {
    if (!currentRead(ticket)) return strdup("cancelled");
    @autoreleasepool {
        @try {
            if (@available(macOS 14.0, *)) {
                NSBundle *bundle = NSBundle.mainBundle;
                if (![bundle.bundlePath.pathExtension isEqualToString:@"app"] ||
                    ![bundle objectForInfoDictionaryKey:@"NSCalendarsFullAccessUsageDescription"]) return strdup("bundle");
                if (NSThread.isMainThread) return NULL;
                EKEventStore *store = [EKEventStore new];
                if (request && [EKEventStore authorizationStatusForEntityType:EKEntityTypeEvent] == EKAuthorizationStatusNotDetermined) {
                    dispatch_semaphore_t ready = dispatch_semaphore_create(0);
                    if (!currentRead(ticket)) return strdup("cancelled");
                    [store requestFullAccessToEventsWithCompletion:^(BOOL granted __unused, NSError *error __unused) {
                        dispatch_semaphore_signal(ready);
                    }];
                    if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC))) return NULL;
                }
                if (!currentRead(ticket)) return strdup("cancelled");
                if (!hz_calendar_authorized()) return strdup("permission");
                // Keep the last authorized store alive for change notifications.
                [storeLock() lock];
                if (currentRead(ticket)) observedStore = store;
                [storeLock() unlock];
                NSData *json = [NSData dataWithBytes:selected length:strlen(selected)];
                NSArray *selection = [NSJSONSerialization JSONObjectWithData:json options:0 error:nil];
                if (![selection isKindOfClass:NSArray.class]) return NULL;
                NSDictionary *result = snapshot(store, year, month, day, days, titles, selection, ticket);
                if (!result || !currentRead(ticket) || !hz_calendar_authorized()) return NULL;
                NSData *out = [NSJSONSerialization dataWithJSONObject:result options:0 error:nil];
                return out ? strndup(out.bytes,out.length) : NULL;
            }
            return strdup("unsupported");
        } @catch (NSException *exception) {
            return NULL;
        }
    }
}

void hz_calendar_free(char *p) { free(p); }
