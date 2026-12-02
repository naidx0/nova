// poke: press, scroll, hover and type into ONE app's own window by posting events to its pid. The real pointer never moves
// and no other app is touched, so a walk can click its own test instance while the owner works.
//
//   clang -fobjc-arc -O2 -framework AppKit tools/poke/poke.m -o <dir>/poke   (tools/poke/poke.test.mjs builds and checks it)
//   poke <pid> info                          window number, frame (points, top-left origin), onscreen
//   poke <pid> click x y [count]             left press and release; count 2 is a double click
//   poke <pid> rclick x y                    right press and release
//   poke <pid> move x y                      hover
//   poke <pid> drag x1 y1 x2 y2              press, ten drag steps, release
//   poke <pid> scroll x y dy                 dy points; positive scrolls down (content moves up)
//   poke <pid> key name [cmd,shift,alt,ctrl] a..z, 0..9, enter tab space backspace esc left right up down comma slash period
//   poke <pid> type text                     each character as a key with its text
//   poke <pid> shot out.png                  capture that window only
//   poke <pid> rawclick x y                  the old plain posted press (screen point, no window number): never arrives
//   poke selftest                            positive and negative control on a window of its own, off screen; 0 if both hold
// x y are points from the top-left of the pid's largest normal window (= pixels of a 1x shot of it). POKE_DRY=1 prints the
// events instead of posting them.
//
// Why presses need care: AppKit turns a CGEvent posted to a pid into an NSEvent by the event's window number (field 51) and
// reads its location as a point in that window. A plain CGEventCreateMouseEvent has no window number and a screen point, so
// the window gets the press at its corner (0, height) and drops it before any view: keys and moves arrive, presses and
// scrolls do not. An NSEvent made with the window number carries a window point, but -[NSEvent CGEvent] flips y by the main
// screen's height while the receiver flips by the window's height. Passing y = mainScreenHeight - y lands the press where meant.
#import <AppKit/AppKit.h>
#include <unistd.h>

static BOOL dry;
static void fail(NSString *s) { fprintf(stderr, "%s\n", s.UTF8String); exit(2); }

typedef struct { long number; CGRect frame; BOOL onscreen; } Win;

static Win windowOf(pid_t pid) {
    Win best = {0};
    CFArrayRef all = CGWindowListCopyWindowInfo(kCGWindowListOptionAll, kCGNullWindowID);
    for (NSDictionary *w in (__bridge NSArray *)all) {
        if ([w[(id)kCGWindowOwnerPID] intValue] != pid || [w[(id)kCGWindowLayer] intValue] != 0) continue;
        CGRect r;
        if (!CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)w[(id)kCGWindowBounds], &r)) continue;
        if (r.size.width < 100 || r.size.height < 100) continue;
        if (!best.number || r.size.width * r.size.height > best.frame.size.width * best.frame.size.height)
            best = (Win){[w[(id)kCGWindowNumber] longValue], r, [w[(id)kCGWindowIsOnscreen] boolValue]};
    }
    if (all) CFRelease(all);
    if (!best.number) fail([NSString stringWithFormat:@"poke: no window for pid %d", pid]);
    return best;
}

static CGFloat mainHeight(void) { return CGDisplayBounds(CGMainDisplayID()).size.height; }

/// A mouse event addressed to window `w` at window point (x, y) from its top-left. The caller releases it.
static CGEventRef mouse(NSEventType type, Win w, CGFloat x, CGFloat y, long clicks) {
    BOOL pressed = type == NSEventTypeLeftMouseDown || type == NSEventTypeRightMouseDown || type == NSEventTypeLeftMouseDragged;
    NSEvent *e = [NSEvent mouseEventWithType:type location:NSMakePoint(x, mainHeight() - y) modifierFlags:0
                                   timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.number context:nil
                                 eventNumber:0 clickCount:clicks pressure:pressed ? 1 : 0];
    if (!e || !e.CGEvent) fail(@"poke: could not build a mouse event");
    return (CGEventRef)CFRetain(e.CGEvent);
}

/// The old way, kept for the negative control: a plain CGEvent at the screen point, no window number.
static CGEventRef rawPress(CGEventType type, Win w, CGFloat x, CGFloat y) {
    CGEventRef e = CGEventCreateMouseEvent(NULL, type, CGPointMake(w.frame.origin.x + x, w.frame.origin.y + y), kCGMouseButtonLeft);
    CGEventSetIntegerValueField(e, kCGMouseEventClickState, 1);
    return e;
}

static CGEventRef scrollEvent(Win w, CGFloat x, CGFloat y, int dy) {
    CGEventRef e = mouse(NSEventTypeMouseMoved, w, x, y, 0);
    CGEventSetType(e, kCGEventScrollWheel);
    CGEventSetIntegerValueField(e, kCGScrollWheelEventIsContinuous, 1);
    CGEventSetIntegerValueField(e, kCGScrollWheelEventPointDeltaAxis1, -dy);
    CGEventSetDoubleValueField(e, kCGScrollWheelEventFixedPtDeltaAxis1, -dy);
    CGEventSetIntegerValueField(e, kCGScrollWheelEventDeltaAxis1, dy > 0 ? -1 : 1);
    return e;
}

static void post(pid_t pid, CGEventRef e, double pause) {
    if (dry) {
        CGPoint p = CGEventGetLocation(e);
        printf("event type=%d window=%lld at=%.0f,%.0f\n", CGEventGetType(e), CGEventGetIntegerValueField(e, 51), p.x, p.y);
    } else CGEventPostToPid(pid, e);
    CFRelease(e);
    usleep((useconds_t)(pause * 1e6));
}

static int keyCode(NSString *name) {
    NSDictionary *k = @{@"a": @0, @"s": @1, @"d": @2, @"f": @3, @"h": @4, @"g": @5, @"z": @6, @"x": @7, @"c": @8, @"v": @9,
        @"b": @11, @"q": @12, @"w": @13, @"e": @14, @"r": @15, @"y": @16, @"t": @17, @"o": @31, @"u": @32, @"i": @34,
        @"p": @35, @"l": @37, @"j": @38, @"k": @40, @"n": @45, @"m": @46, @"enter": @36, @"tab": @48, @"space": @49,
        @"backspace": @51, @"esc": @53, @"left": @123, @"right": @124, @"down": @125, @"up": @126, @"comma": @43,
        @"slash": @44, @"period": @47, @"1": @18, @"2": @19, @"3": @20, @"4": @21, @"5": @23, @"6": @22, @"7": @26,
        @"8": @28, @"9": @25, @"0": @29};
    NSNumber *c = k[name];
    return c ? c.intValue : -1;
}

static void key(pid_t pid, CGKeyCode code, CGEventFlags flags, NSString *text) {
    for (int down = 1; down >= 0; down--) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, code, down);
        CGEventSetFlags(e, flags);
        if (text) {
            UniChar u[8]; NSUInteger n = MIN(text.length, 8);
            [text getCharacters:u range:NSMakeRange(0, n)];
            CGEventKeyboardSetUnicodeString(e, n, u);
        }
        post(pid, e, 0.03);
    }
}

// selftest: a window of our own, off every screen, records what reaches its view.
@interface Probe : NSView
@property NSMutableArray<NSString *> *seen;
@end
@implementation Probe
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)acceptsFirstMouse:(NSEvent *)e { return YES; }
- (void)note:(NSEvent *)e as:(NSString *)what {
    [self.seen addObject:[NSString stringWithFormat:@"%@ %d %d", what, (int)e.locationInWindow.x,
                                                    (int)(self.bounds.size.height - e.locationInWindow.y)]];
}
- (void)mouseDown:(NSEvent *)e { [self note:e as:@"down"]; }
- (void)mouseUp:(NSEvent *)e { [self note:e as:@"up"]; }
- (void)scrollWheel:(NSEvent *)e { [self note:e as:@"scroll"]; }
- (void)keyDown:(NSEvent *)e { [self.seen addObject:@"key"]; }
@end
@interface KeyWindow : NSWindow
@end
@implementation KeyWindow
- (BOOL)canBecomeKeyWindow { return YES; }
@end

static int selftest(void) {
    NSApplication *app = NSApplication.sharedApplication;
    app.activationPolicy = NSApplicationActivationPolicyAccessory;
    NSWindow *w = [[KeyWindow alloc] initWithContentRect:NSMakeRect(-20000, -20000, 400, 300) styleMask:NSWindowStyleMaskBorderless
                                                 backing:NSBackingStoreBuffered defer:NO];
    Probe *v = [[Probe alloc] initWithFrame:NSMakeRect(0, 0, 400, 300)];
    v.seen = [NSMutableArray new];
    w.contentView = v;
    [w orderFrontRegardless];
    [w makeKeyWindow];
    [w makeFirstResponder:v];
    NSString *me = [NSString stringWithFormat:@"%d", getpid()];
    NSString *exe = NSProcessInfo.processInfo.arguments[0];
    // A process's events posted to itself do not reach its views, so the presses come from a child, as in a walk.
    void (^run)(NSArray *) = ^(NSArray *args) {
        NSTask *t = [NSTask launchedTaskWithLaunchPath:exe arguments:[@[me] arrayByAddingObjectsFromArray:args]];
        [t waitUntilExit];
    };
    dispatch_async(dispatch_get_global_queue(0, 0), ^{
        usleep(300000);
        run(@[@"rawclick", @"100", @"150"]);
        usleep(200000);
        dispatch_sync(dispatch_get_main_queue(), ^{ [v.seen addObject:@"--"]; });
        run(@[@"click", @"100", @"150"]);
        run(@[@"scroll", @"120", @"60", @"40"]);
        run(@[@"key", @"a"]);
        usleep(300000);
        dispatch_async(dispatch_get_main_queue(), ^{
            NSUInteger cut = [v.seen indexOfObject:@"--"];
            NSArray *raw = [v.seen subarrayWithRange:NSMakeRange(0, cut)];
            NSArray *fixed = [v.seen subarrayWithRange:NSMakeRange(cut + 1, v.seen.count - cut - 1)];
            printf("raw press reached the view: %s\n", raw.count ? [raw componentsJoinedByString:@", "].UTF8String : "nothing");
            printf("poke reached the view: %s\n", fixed.count ? [fixed componentsJoinedByString:@", "].UTF8String : "nothing");
            if (![fixed containsObject:@"key"]) { printf("selftest: not even a key arrived; this process may not post events here\n"); exit(3); }
            BOOL ok = raw.count == 0 && [fixed containsObject:@"down 100 150"] && [fixed containsObject:@"up 100 150"]
                      && [fixed containsObject:@"scroll 120 60"];
            printf("%s\n", ok ? "selftest: ok" : "selftest: FAILED");
            exit(ok ? 0 : 1);
        });
    });
    [app run];
    return 1;
}

static CGFloat num(NSArray<NSString *> *a, NSUInteger i) {
    if (i >= a.count) fail([NSString stringWithFormat:@"poke: needs a number at %lu", (unsigned long)i + 1]);
    return a[i].doubleValue;
}

int main(int argc, const char **argv) {
    @autoreleasepool {
        dry = [NSProcessInfo.processInfo.environment[@"POKE_DRY"] isEqual:@"1"];
        NSMutableArray<NSString *> *a = [NSMutableArray new];
        for (int i = 1; i < argc; i++) [a addObject:@(argv[i])];
        if (a.count == 1 && [a[0] isEqual:@"selftest"]) return selftest();
        if (a.count < 2 || a[0].intValue <= 0) fail(@"usage: poke <pid> info|click|rclick|move|drag|scroll|key|type|shot ... | poke selftest");
        pid_t pid = a[0].intValue;
        NSString *cmd = a[1];
        NSArray<NSString *> *r = [a subarrayWithRange:NSMakeRange(2, a.count - 2)];
        Win w = windowOf(pid);
        if ([cmd isEqual:@"info"]) {
            printf("%ld %d %d %d %d %s\n", w.number, (int)w.frame.origin.x, (int)w.frame.origin.y, (int)w.frame.size.width,
                   (int)w.frame.size.height, w.onscreen ? "onscreen" : "offscreen");
        } else if ([cmd isEqual:@"click"] || [cmd isEqual:@"rclick"]) {
            BOOL left = [cmd isEqual:@"click"];
            CGFloat x = num(r, 0), y = num(r, 1);
            long n = r.count > 2 ? MAX(1, r[2].integerValue) : 1;
            post(pid, mouse(NSEventTypeMouseMoved, w, x, y, 0), 0.1);
            for (long i = 1; i <= n; i++) {
                post(pid, mouse(left ? NSEventTypeLeftMouseDown : NSEventTypeRightMouseDown, w, x, y, i), 0.06);
                post(pid, mouse(left ? NSEventTypeLeftMouseUp : NSEventTypeRightMouseUp, w, x, y, i), 0.08);
            }
        } else if ([cmd isEqual:@"rawclick"]) {
            post(pid, rawPress(kCGEventLeftMouseDown, w, num(r, 0), num(r, 1)), 0.06);
            post(pid, rawPress(kCGEventLeftMouseUp, w, num(r, 0), num(r, 1)), 0.04);
        } else if ([cmd isEqual:@"move"]) {
            post(pid, mouse(NSEventTypeMouseMoved, w, num(r, 0), num(r, 1), 0), 0.04);
        } else if ([cmd isEqual:@"drag"]) {
            CGFloat x1 = num(r, 0), y1 = num(r, 1), x2 = num(r, 2), y2 = num(r, 3);
            post(pid, mouse(NSEventTypeMouseMoved, w, x1, y1, 0), 0.1);
            post(pid, mouse(NSEventTypeLeftMouseDown, w, x1, y1, 1), 0.1);
            for (int i = 1; i <= 10; i++)
                post(pid, mouse(NSEventTypeLeftMouseDragged, w, x1 + (x2 - x1) * i / 10, y1 + (y2 - y1) * i / 10, 1), 0.03);
            post(pid, mouse(NSEventTypeLeftMouseUp, w, x2, y2, 1), 0.04);
        } else if ([cmd isEqual:@"scroll"]) {
            CGFloat x = num(r, 0), y = num(r, 1);
            int left = (int)num(r, 2);
            post(pid, mouse(NSEventTypeMouseMoved, w, x, y, 0), 0.08);
            while (left != 0) { int step = left > 0 ? MIN(40, left) : MAX(-40, left); post(pid, scrollEvent(w, x, y, step), 0.03); left -= step; }
        } else if ([cmd isEqual:@"key"]) {
            int code = r.count ? keyCode(r[0]) : -1;
            if (code < 0) fail(@"poke: unknown key");
            CGEventFlags f = 0;
            for (NSString *m in (r.count > 1 ? [r[1] componentsSeparatedByString:@","] : @[])) {
                if ([m isEqual:@"cmd"]) f |= kCGEventFlagMaskCommand;
                else if ([m isEqual:@"shift"]) f |= kCGEventFlagMaskShift;
                else if ([m isEqual:@"alt"]) f |= kCGEventFlagMaskAlternate;
                else if ([m isEqual:@"ctrl"]) f |= kCGEventFlagMaskControl;
                else fail([NSString stringWithFormat:@"poke: unknown modifier %@", m]);
            }
            key(pid, (CGKeyCode)code, f, nil);
        } else if ([cmd isEqual:@"type"]) {
            NSString *t = r.count ? r[0] : @"";
            for (NSUInteger i = 0; i < t.length; i++) {
                NSString *ch = [t substringWithRange:NSMakeRange(i, 1)];
                int code = keyCode(ch.lowercaseString);
                BOOL upper = ![ch isEqual:ch.lowercaseString];
                key(pid, (CGKeyCode)(code >= 0 ? code : ([ch isEqual:@" "] ? 49 : 0)), upper ? kCGEventFlagMaskShift : 0, ch);
            }
        } else if ([cmd isEqual:@"shot"]) {
            if (!r.count) fail(@"poke: shot needs a path");
            NSTask *t = [NSTask launchedTaskWithLaunchPath:@"/usr/sbin/screencapture"
                                                 arguments:@[@"-x", @"-o", @"-l", [NSString stringWithFormat:@"%ld", w.number], r[0]]];
            [t waitUntilExit];
            return t.terminationStatus;
        } else fail([NSString stringWithFormat:@"poke: unknown command %@", cmd]);
    }
    return 0;
}
