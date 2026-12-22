#import <AppKit/AppKit.h>
#import <UserNotifications/UserNotifications.h>

// All mutable state belongs to the main queue, including acknowledgements.
// Allow only the real app bundle to contact the system notification service.
static UNUserNotificationCenter *center;
static NSMutableArray *events;
static int permission;
static NSUInteger refreshToken, syncToken, retainToken;
static NSString *const prefix = @"bearing.task.";
static NSString *const category = @"BearingTask";
static NSString *const ledgerKey = @"BearingScheduledReminders";

static void event(NSString *action, NSString *key) {
    [events addObject:@[action, key ?: @""]];
}

@interface BearingReminders : NSObject <UNUserNotificationCenterDelegate>
@end
@implementation BearingReminders
- (void)userNotificationCenter:(UNUserNotificationCenter *)sender
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))completion {
    UNNotificationPresentationOptions options = 0;
    if (@available(macOS 11.0, *)) {
        options = UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList;
    } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        options = UNNotificationPresentationOptionAlert;
#pragma clang diagnostic pop
    }
    if (notification.request.content.sound) options |= UNNotificationPresentationOptionSound;
    completion(options);
}
- (void)userNotificationCenter:(UNUserNotificationCenter *)sender
didReceiveNotificationResponse:(UNNotificationResponse *)response
         withCompletionHandler:(void (^)(void))completion {
    UNNotificationRequest *request = response.notification.request;
    NSString *action = response.actionIdentifier;
    if ([action isEqual:UNNotificationDefaultActionIdentifier]) action = @"open";
    if ([request.identifier hasPrefix:prefix] &&
        [@[@"open", @"complete", @"snooze"] containsObject:action]) {
        dispatch_async(dispatch_get_main_queue(), ^{
            event(action, request.content.userInfo[@"key"]);
            completion();
        });
    } else {
        completion();
    }
}
@end

void hz_notifications_refresh(void) {
    if (!center) return;
    NSUInteger token = ++refreshToken;
    [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (token != refreshToken) return;
            switch (settings.authorizationStatus) {
                case UNAuthorizationStatusNotDetermined: permission = 2; break;
                case UNAuthorizationStatusDenied: permission = 3; break;
                case UNAuthorizationStatusAuthorized:
                case UNAuthorizationStatusProvisional: permission = 4; break;
                default: permission = 0; break;
            }
        });
    }];
}

static bool installed;
void hz_notifications_install(void) {
    installed = true;
    if (center || ![NSBundle.mainBundle.bundleIdentifier isEqual:@"com.woodwm.horizons"]) return;
    center = UNUserNotificationCenter.currentNotificationCenter;
    static BearingReminders *delegate;
    delegate = [BearingReminders new];
    center.delegate = delegate;
    events = [NSMutableArray array];
    UNNotificationActionOptions foreground = UNNotificationActionOptionForeground;
    NSArray *actions = @[
        [UNNotificationAction actionWithIdentifier:@"complete" title:@"Complete"
            options:foreground | UNNotificationActionOptionAuthenticationRequired],
        [UNNotificationAction actionWithIdentifier:@"snooze" title:@"Snooze 10 min" options:foreground]
    ];
    UNNotificationCategory *task = [UNNotificationCategory categoryWithIdentifier:category
        actions:actions intentIdentifiers:@[] options:0];
    [center setNotificationCategories:[NSSet setWithObject:task]];
    permission = 1;
    hz_notifications_refresh();
}

int hz_notifications_status(void) { return permission; }
void hz_notifications_request(void) {
    if (!center) return;
    if (permission != 2) return;
    permission = 1;
    ++refreshToken;
    [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound
        completionHandler:^(BOOL granted __unused, NSError *error __unused) {
            dispatch_async(dispatch_get_main_queue(), ^{
                hz_notifications_refresh();
            });
        }];
}

void hz_notifications_sound(void) {
    if (installed) NSBeep();
}

void hz_notifications_test(bool sound) {
    if (!center) return;
    UNMutableNotificationContent *content = [UNMutableNotificationContent new];
    content.title = @"Bearing";
    content.body = @"Your test reminder is ready.";
    if (sound) content.sound = UNNotificationSound.defaultSound;
    [center addNotificationRequest:[UNNotificationRequest requestWithIdentifier:@"bearing.test"
        content:content trigger:nil] withCompletionHandler:^(NSError *error) {
        if (error) dispatch_async(dispatch_get_main_queue(), ^{ event(@"failed", @""); });
    }];
}

static NSArray *decode(const char *json) {
    NSData *data = [NSData dataWithBytes:json length:strlen(json)];
    return [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
}

void hz_notifications_retain(const char *json) {
    if (!center) return;
    NSSet *ids = [NSSet setWithArray:decode(json)];
    NSUInteger token = ++retainToken;
    [center getDeliveredNotificationsWithCompletionHandler:^(NSArray<UNNotification *> *items) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (token != retainToken) return;
            NSMutableArray *obsolete = [NSMutableArray array];
            for (UNNotification *item in items) {
                UNNotificationRequest *r = item.request;
                if ([r.identifier hasPrefix:prefix] && ![ids containsObject:r.content.userInfo[@"task"]])
                    [obsolete addObject:r.identifier];
            }
            if (obsolete.count) [center removeDeliveredNotificationsWithIdentifiers:obsolete];
        });
    }];
}

// Persist only opaque identifiers for accepted requests. After a quit or sleep,
// a past accepted trigger must not be replayed even if its banner was dismissed.
// Keep the trigger time in the identifier so a snooze gets its own request.
static NSMutableSet<NSString *> *accepted;
static NSMutableSet<NSString *> *adding;
static NSSet<NSString *> *wanted;

static void saveAccepted(void) {
    [NSUserDefaults.standardUserDefaults setObject:accepted.allObjects forKey:ledgerKey];
}

static void schedule(NSDictionary *entry, NSString *identifier, bool sound,
                     UNNotificationRequest *existing) {
    NSString *key = entry[@"key"];
    long long at = [entry[@"at"] longLongValue];
    bool due = at <= NSDate.date.timeIntervalSince1970;
    if ([adding containsObject:identifier]) return;
    if (due && ([accepted containsObject:identifier] || existing)) {
        event(@"delivered", key);
        return;
    }
    UNNotificationContent *old = existing.content;
    if (old && [old.title isEqual:entry[@"title"]] && [old.body isEqual:entry[@"body"]]
        && (old.sound != nil) == sound) return;

    UNMutableNotificationContent *content = [UNMutableNotificationContent new];
    content.categoryIdentifier = category;
    content.title = entry[@"title"];
    content.body = entry[@"body"];
    content.userInfo = @{@"key": key, @"task": entry[@"task"]};
    if (sound) content.sound = UNNotificationSound.defaultSound;
    UNNotificationTrigger *trigger = nil;
    if (!due) {
        NSCalendar *utc = [[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian];
        utc.timeZone = [NSTimeZone timeZoneForSecondsFromGMT:0];
        NSCalendarUnit parts = NSCalendarUnitYear | NSCalendarUnitMonth | NSCalendarUnitDay |
            NSCalendarUnitHour | NSCalendarUnitMinute | NSCalendarUnitSecond;
        NSDateComponents *date = [utc components:parts fromDate:[NSDate dateWithTimeIntervalSince1970:at]];
        date.calendar = utc;
        date.timeZone = utc.timeZone;
        trigger = [UNCalendarNotificationTrigger triggerWithDateMatchingComponents:date repeats:NO];
    }
    UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:identifier
        content:content trigger:trigger];
    [adding addObject:identifier];
    [center addNotificationRequest:request withCompletionHandler:^(NSError *error) {
        dispatch_async(dispatch_get_main_queue(), ^{
            [adding removeObject:identifier];
            if (![wanted containsObject:identifier]) {
                [center removePendingNotificationRequestsWithIdentifiers:@[identifier]];
                return;
            }
            if (error) {
                event(@"failed", key);
                return;
            }
            [accepted addObject:identifier];
            saveAccepted();
            if (due) event(@"delivered", key);
        });
    }];
}

void hz_notifications_sync(const char *json, bool sound) {
    if (!center) return;
    if (!accepted) {
        NSArray *saved = [NSUserDefaults.standardUserDefaults arrayForKey:ledgerKey];
        accepted = [NSMutableSet setWithArray:saved ?: @[]];
        adding = [NSMutableSet set];
    }
    NSUInteger token = ++syncToken;
    NSMutableDictionary *entries = [NSMutableDictionary dictionary];
    for (NSDictionary *entry in decode(json)) {
        NSString *identifier = [NSString stringWithFormat:@"%@%@:%@", prefix, entry[@"key"], entry[@"at"]];
        entries[identifier] = entry;
    }
    wanted = [NSSet setWithArray:entries.allKeys];
    [center getPendingNotificationRequestsWithCompletionHandler:^(NSArray<UNNotificationRequest *> *pending) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (token != syncToken) return;
            NSMutableDictionary *existing = [NSMutableDictionary dictionary];
            NSMutableArray *obsolete = [NSMutableArray array];
            for (UNNotificationRequest *r in pending) {
                if (![r.identifier hasPrefix:prefix]) continue;
                if ([wanted containsObject:r.identifier]) existing[r.identifier] = r;
                else [obsolete addObject:r.identifier];
            }
            if (obsolete.count) [center removePendingNotificationRequestsWithIdentifiers:obsolete];
            [accepted intersectSet:wanted];
            [accepted addObjectsFromArray:existing.allKeys];
            saveAccepted();
            for (NSString *identifier in entries)
                schedule(entries[identifier], identifier, sound, existing[identifier]);
        });
    }];
}

char *hz_notifications_poll(void) {
    if (!events.count) return NULL;
    NSData *json = [NSJSONSerialization dataWithJSONObject:events.firstObject options:0 error:nil];
    [events removeObjectAtIndex:0];
    return strdup([[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding].UTF8String);
}
void hz_notifications_free(char *ptr) { free(ptr); }
