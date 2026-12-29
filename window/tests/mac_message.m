// Sends real messages of a Mac with the calls that the kit makes for Nova (lib/platform/src/mac/notify.rs), and writes down
// what the system answers. It has a name and an id of its own, so Nova is asked nothing and allowed nothing by it.
// Made and started by mac_message.sh.
#import <Cocoa/Cocoa.h>
#import <UserNotifications/UserNotifications.h>

static NSDate *began;
static FILE *file;
static UNUserNotificationCenter *center;
static BOOL pressed;

static void say(NSString *words) {
    @synchronized(began) {
        fprintf(file, "%6.1f s  %s\n", -began.timeIntervalSinceNow, words.UTF8String);
        fflush(file);
    }
}

/// The window goes on while this waits, as presses come in there.
static BOOL rests(double seconds, BOOL (^until)(void)) {
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:seconds];
    while (end.timeIntervalSinceNow > 0 && !(until && until()))
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
    return until && until();
}

/// Asks the system something, and goes on when it has answered.
static void asks(NSString *what, double seconds, void (^of)(void (^done)(void))) {
    __block _Atomic BOOL is = NO;
    of(^{ is = YES; });
    if (!rests(seconds, ^{ return (BOOL)is; })) say([what stringByAppendingString:@": NO ANSWER"]);
}

static void settings(NSString *when) {
    asks(when, 10, ^(void (^done)(void)) {
        [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *it) {
            NSArray *may = @[@"not asked yet", @"refused", @"allowed", @"provisional"];
            NSArray *style = @[@"none", @"banner, goes by itself", @"alert, stays"];
            NSString *(^on)(UNNotificationSetting) = ^(UNNotificationSetting is) {
                return is == UNNotificationSettingEnabled ? @"on" : @"off";
            };
            say([NSString stringWithFormat:@"%@: %@, style %@, sound %@, in the list %@, on a locked screen %@", when,
                 it.authorizationStatus < 4 ? may[it.authorizationStatus] : @"?", it.alertStyle < 3 ? style[it.alertStyle] : @"?",
                 on(it.soundSetting), on(it.notificationCenterSetting), on(it.lockScreenSetting)]);
            done();
        }];
    });
}

static void post(NSString *name, NSString *title, NSString *body, NSArray<NSString *> *answers) {
    static NSMutableSet *kinds;
    if (!kinds) kinds = [NSMutableSet new];
    NSMutableArray *buttons = [NSMutableArray new];
    for (NSString *it in answers)
        [buttons addObject:[UNNotificationAction actionWithIdentifier:it title:it
                                                              options:UNNotificationActionOptionAuthenticationRequired]];
    NSString *kind = [NSString stringWithFormat:@"kind.%lu", kinds.count];
    [kinds addObject:[UNNotificationCategory categoryWithIdentifier:kind actions:buttons intentIdentifiers:@[] options:0]];
    [center setNotificationCategories:kinds];
    UNMutableNotificationContent *it = [UNMutableNotificationContent new];
    it.title = title;
    it.body = body;
    it.categoryIdentifier = kind;
    it.sound = UNNotificationSound.defaultSound;
    NSString *what = [NSString stringWithFormat:@"send \"%@\" with %lu buttons", name, answers.count];
    asks(what, 10, ^(void (^done)(void)) {
        [center addNotificationRequest:[UNNotificationRequest requestWithIdentifier:name content:it trigger:nil]
                 withCompletionHandler:^(NSError *no) {
                     say([NSString stringWithFormat:@"%@: %@", what, no ? no.description : @"the system took it"]);
                     done();
                 }];
    });
}

static void stands(NSString *when) {
    asks(when, 10, ^(void (^done)(void)) {
        [center getDeliveredNotificationsWithCompletionHandler:^(NSArray<UNNotification *> *all) {
            NSMutableArray *names = [NSMutableArray new];
            for (UNNotification *it in all)
                [names addObject:[NSString stringWithFormat:@"%@ (%lu letters)", it.request.identifier,
                                                            it.request.content.body.length]];
            say([NSString stringWithFormat:@"%@: %lu there, %@", when, all.count, [names componentsJoinedByString:@", "]]);
            done();
        }];
    });
}

@interface Test : NSObject <NSApplicationDelegate, UNUserNotificationCenterDelegate>
@end

@implementation Test
- (void)userNotificationCenter:(UNUserNotificationCenter *)c
       willPresentNotification:(UNNotification *)it
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))answer {
    answer(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList | UNNotificationPresentationOptionSound);
}

- (void)userNotificationCenter:(UNUserNotificationCenter *)c
    didReceiveNotificationResponse:(UNNotificationResponse *)it
             withCompletionHandler:(void (^)(void))done {
    NSString *what = it.actionIdentifier, *name = it.notification.request.identifier;
    if ([what isEqual:UNNotificationDefaultActionIdentifier]) what = @"the message itself";
    dispatch_async(dispatch_get_main_queue(), ^{
        say([NSString stringWithFormat:@"pressed on \"%@\": %@. In front by itself: %@", name, what, NSApp.isActive ? @"yes" : @"no"]);
        // As the kit brings a window to the front. "Open" on a message needs that.
        [NSApp unhide:nil];
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        [NSApp activateIgnoringOtherApps:YES];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            say([NSString stringWithFormat:@"a second after it asked to be in front: %@", NSApp.isActive ? @"it is" : @"it is NOT"]);
            pressed = YES;
        });
    });
    done();
}

- (void)applicationDidFinishLaunching:(NSNotification *)n {
    [self performSelector:@selector(steps) withObject:nil afterDelay:0];
}

- (void)steps {
    // The longest command that Nova lets one allow there: all of it has to be seen.
    NSString *command = @"git push --force-with-lease origin lane/fix-the-login-on-safari-26:main #END";
    NSAssert(command.length == 76, @"%lu", command.length);
    settings(@"before");
    asks(@"asked for leave", 120, ^(void (^done)(void)) {
        [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound
                              completionHandler:^(BOOL yes, NSError *no) {
                                  say([NSString stringWithFormat:@"asked for leave: %@ %@", yes ? @"yes" : @"no", no ?: @""]);
                                  done();
                              }];
    });
    settings(@"after");
    // The person is in another program when Nova calls them.
    [NSApp hide:nil];
    rests(2, nil);
    post(@"one", @"Fix the login, Shop", [@"May I run this?\n" stringByAppendingString:command], @[@"Allow", @"Do not allow"]);
    rests(12, ^{ return pressed; });
    stands(@"after the first");
    [NSApp hide:nil];
    pressed = NO;
    post(@"one", @"Fix the login, Shop", @"It took the place of the first. Please press Open.\nThere are three buttons now.",
         @[@"Open", @"Green", @"Later"]);
    rests(1, nil);
    stands(@"after another one of the same name");
    if (!rests(40, ^{ return pressed; })) say(@"nobody pressed in 40 s");
    [NSApp hide:nil];
    post(@"two", @"Answered elsewhere", @"This one goes away by itself in five seconds.", @[]);
    rests(5, nil);
    stands(@"before both are taken away");
    [center removeDeliveredNotificationsWithIdentifiers:@[@"one", @"two"]];
    [center removePendingNotificationRequestsWithIdentifiers:@[@"one", @"two"]];
    rests(2, nil);
    stands(@"after they were taken away");
    say(@"END");
    [NSApp terminate:nil];
}
@end

int main(int many, char **words) {
    @autoreleasepool {
        if (many < 2 || !(file = fopen(words[1], "w"))) return 2;
        began = [NSDate date];
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        center = UNUserNotificationCenter.currentNotificationCenter;
        Test *test = [Test new];
        center.delegate = test;
        NSApp.delegate = test;
        [NSApp run];
    }
}
