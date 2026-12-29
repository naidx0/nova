// Goes into a Nova that a walk started, and into no other program. Its window lies below the picture of the desktop, where
// nobody sees it, never takes the front or the keyboard, has no picture in the Dock, and draws all the same.
//
//   clang -dynamiclib -fobjc-arc -framework Cocoa -framework QuartzCore -framework Carbon -framework Metal \
//     -F/System/Library/PrivateFrameworks -framework SkyLight unseen.m -o unseen.dylib
//
// Lines from the pipe in NOVA_UNSEEN_PIPE are for the web page alone, which the kit's own way cannot reach:
// `press x y`, `wheel x y by`. Points from the window's upper left corner. The number of the window goes to stderr.
// `chord letter code [cmd|shift|ctrl|alt] ...` goes the way of a real one: to the window, to the menu bar, and then to
// whoever has the keyboard. Who took it goes to stderr.
//
// To measure how the window moves, one step for each refresh of the screen, as two fingers and a hand on the mouse give
// them: `fingers x y by times`, `hand x y by times` (held, to the side). `DONE` goes to stderr after the last one.
//
// The keys that Nova asks of the whole system never reach the system: `hotkey` presses them here, and `HOTKEY` with the
// second goes to stderr. With NOVA_UNSEEN_DRAWS each picture says `SHOWN <window> <second>` as the system gets it, and each
// program `BEGAN <process> <second> <words>`. With NOVA_UNSEEN_LETTER a letter is typed after each picture until the box takes
// one: `TAKES <process> <second of that picture>`.
// `quit` is Cmd+Q as the system hands it over: `quit large`, `quit page` (the page in front has
// the keyboard), `quit small`, or `quit sheet`, with a question over the large
// window. QUIT with the second goes to stderr.
// `sign` is a plain press on Nova's sign in the bar of the system, which is not there: a window of that kind takes it.
// `front page` or `front window`: from then on Nova is the program in front, for itself alone, and that has its keyboard.
// `press letter code [cmd|shift|ctrl|alt] ...` is then a key as the system hands it over.  `touch x y` is a press in it. `js words` asks the page in front,
// and `JS` with the answer goes to stderr. The clipboard of the person is never touched: this Nova and its pages have
// one of their own, which `board` tells, `board clear` empties and `board set words` fills. What would hide or fold a window
// or bring up the sheet for printing says HIDES, FOLDS or PRINTS instead.
// `glass x y` says `GLASS <ms since 1970> <rrggbb>` each time that this point of the window changes as the system shows it.
// `follow` says `LIES <second> [{"url", "at"}]` at each refresh of the screen at which other pages lie in the window.
// `times` says `TIMES {..}`: what the page in front knows of its own loading.
// `close` presses the red button of the largest window, and `dock` is a press on Nova in the Dock.
// A Nova as people get it has no door for a walk. What it tells somebody who cannot see is there all the same: `names` writes
// that down, `does <name>` presses what is called so or begins so, `types words` writes where the keyboard is. When
// NOVA_UNSEEN_PIPE ends in `/`, each Nova makes a pipe of its own in that folder, `<process>`, and answers in `<process>.says`.
// `mouse down|up|drag|move|rdown|rup|mdown|mup x y clicks [cmd|shift|ctrl|alt] ...` goes to the view that lies there,
// `swipe x y by times` is two fingers to the side and `pinch x y by times` two that part. `drop x y path` lets go of a file there.
// With NOVA_UNSEEN_ASKS what the system would open says so and does not open: `MENU` with its lines, `CHOOSES`, `SAYS` with a question, `FILLS` and
// `EMPTIES` for the whole screen, `POPS` with a small window. What it answers is said before: `next menu words`, `next file path`,
// `next answer 1`. `leaves` says which addresses would have gone to other programs.
// With NOVA_UNSEEN_STAYS its pages open nothing but what this computer itself serves, and `KEPT IN` says what was asked for.
#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#import <dlfcn.h>
#import <objc/message.h>
#import <objc/objc-exception.h>
#import <objc/runtime.h>
#import <sys/stat.h>

static void hides(NSWindow *w) {
    w.level = CGWindowLevelForKey(kCGMinimumWindowLevelKey);
    w.collectionBehavior = NSWindowCollectionBehaviorStationary | NSWindowCollectionBehaviorIgnoresCycle;
    w.ignoresMouseEvents = YES;
}

static void swap(Class c, SEL name, id block) {
    Method m = class_getInstanceMethod(c, name);
    if (m) method_setImplementation(m, imp_implementationWithBlock(block));
}

static NSWindow *window(void) {
    NSWindow *best = nil;
    for (NSWindow *w in NSApp.windows)
        if (w.visible && w.frame.origin.x > -20000 && w.frame.size.width * w.frame.size.height > best.frame.size.width * best.frame.size.height) best = w;
    return best;
}

static void ticks(NSView *v) {
    SEL tick = NSSelectorFromString(@"stencilDisplayTick:");
    if ([v respondsToSelector:tick]) ((void (*)(id, SEL, id))objc_msgSend)(v, tick, nil);
    for (NSView *it in v.subviews) ticks(it);
}

static NSEvent *mouse(NSWindow *w, NSEventType type, NSPoint at) {
    return [NSEvent mouseEventWithType:type location:at modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
        windowNumber:w.windowNumber context:nil eventNumber:0 clickCount:1 pressure:1];
}

// Two fingers on this place. Without one the system writes in where the mouse of the person lies.
static NSEvent *scrolls(CGEventRef c, NSPoint at) {
    CGEventSetLocation(c, CGPointMake(at.x, NSMaxY(NSScreen.screens[0].frame) - at.y));
    NSEvent *e = [NSEvent eventWithCGEvent:c];
    CFRelease(c);
    return e;
}

@interface NovaSteps : NSObject
@property NSView *there;
@property NSPoint at;
@property int by, times, done;
@property BOOL hand, across, pinches;
@end

@implementation NovaSteps
- (void)step:(CADisplayLink *)link {
    NSWindow *w = self.there.window;
    int n = self.done++;
    BOOL last = n + 1 >= self.times;
    if (self.hand) {
        NSPoint at = NSMakePoint(self.at.x + self.by * n, self.at.y);
        if (n == 0) [self.there mouseDown:mouse(w, NSEventTypeLeftMouseDown, at)];
        else if (last) [self.there mouseUp:mouse(w, NSEventTypeLeftMouseUp, at)];
        else [self.there mouseDragged:mouse(w, NSEventTypeLeftMouseDragged, at)];
    } else if (self.pinches) {
        // 29 is a gesture, and 8 the kind with which two fingers part.
        CGEventRef c = CGEventCreate(NULL);
        CGEventSetType(c, (CGEventType)29);
        CGEventSetIntegerValueField(c, (CGEventField)110, 8);
        CGEventSetDoubleValueField(c, (CGEventField)113, n == 0 || last ? 0 : self.by / 100.0);
        CGEventSetIntegerValueField(c, (CGEventField)132, n == 0 ? 1 : last ? 4 : 2);
        CGEventSetTimestamp(c, clock_gettime_nsec_np(CLOCK_UPTIME_RAW));
        NSEvent *e = scrolls(c, self.at);
        if (n == 0) fprintf(stderr, "PINCHES %ld\n", (long)e.type);
        [self.there magnifyWithEvent:e];
    } else {
        int by = last ? 0 : self.by;
        CGEventRef c = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 2, self.across ? 0 : by, self.across ? by : 0);
        CGEventSetIntegerValueField(c, kCGScrollWheelEventScrollPhase, n == 0 ? 1 : last ? 4 : 2);
        CGEventSetTimestamp(c, clock_gettime_nsec_np(CLOCK_UPTIME_RAW));
        [self.there scrollWheel:scrolls(c, self.at)];
    }
    if (last) { [link invalidate]; fprintf(stderr, "DONE\n"); }
}
@end

static void chord(NSWindow *w, NSArray<NSString *> *p) {
    NSDictionary *held = @{@"cmd": @(NSEventModifierFlagCommand), @"shift": @(NSEventModifierFlagShift),
        @"ctrl": @(NSEventModifierFlagControl), @"alt": @(NSEventModifierFlagOption)};
    NSUInteger mods = 0;
    for (NSUInteger i = 3; i < p.count; i++) mods |= [held[p[i]] unsignedIntegerValue];
    NSString *letter = p[2].intValue == 36 ? @"\r" : p[1];
    const char *took = "keyboard", *had = object_getClassName(w.firstResponder);
    for (int up = 0; up < 2; up++) {
        NSEvent *e = [NSEvent keyEventWithType:up ? NSEventTypeKeyUp : NSEventTypeKeyDown location:NSZeroPoint modifierFlags:mods
            timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.windowNumber context:nil characters:letter
            charactersIgnoringModifiers:letter isARepeat:NO keyCode:p[2].intValue];
        if (!up && [w performKeyEquivalent:e]) { took = "window"; break; }
        if (!up && [NSApp.mainMenu performKeyEquivalent:e]) { took = "menu bar"; break; }
        if (up) [w.firstResponder keyUp:e]; else [w.firstResponder keyDown:e];
    }
    fprintf(stderr, "CHORD taken by the %s, the keyboard was with %s\n", took, had);
}

static EventHotKeyID keys;
static BOOL unseen;

static OSStatus takes(UInt32 code, UInt32 mods, EventHotKeyID id, EventTargetRef to, OptionBits how, EventHotKeyRef *out) {
    if (!unseen) return RegisterEventHotKey(code, mods, id, to, how, out);
    keys = id;
    *out = (EventHotKeyRef)&keys;
    fprintf(stderr, "KEYS %u %u\n", (unsigned)code, (unsigned)mods);
    return noErr;
}

// Whether this Mac lets Nova see other programs a walk says itself (`see 0`, `see 1`), and the system is never asked: a press
// that would do so says ASKED. Without a word of the walk it is as it really is.
extern bool CGPreflightScreenCaptureAccess(void);
extern bool CGRequestScreenCaptureAccess(void);
static int sees = -1;
static bool may(void) { return sees < 0 || !unseen ? CGPreflightScreenCaptureAccess() : sees; }
static bool asks(void) { fprintf(stderr, "ASKED\n"); return may(); }

static OSStatus gives(EventHotKeyRef it) { return unseen ? noErr : UnregisterEventHotKey(it); }

// AppKit itself asks for the front when it has begun, whatever the program says of itself, and the system may say yes: twice on
// 29 December what a person typed went to a window that nobody saw. So no such question leaves the program.
extern int SLSSetFrontProcessWithInfo(void *, void *, void *, void *, void *, void *);
extern int CPSSetFrontProcessWithOptions(void *, void *, void *);
extern int SLPSSetFrontProcessWithOptions(void *, void *, void *);
static int kept(const char *what) { fprintf(stderr, "KEPT FROM THE FRONT %d %s\n", getpid(), what); return 0; }
static int front_info(void *a, void *b, void *c, void *d, void *e, void *f) { return unseen ? kept("info") : SLSSetFrontProcessWithInfo(a, b, c, d, e, f); }
static int front_cps(void *a, void *b, void *c) { return unseen ? kept("cps") : CPSSetFrontProcessWithOptions(a, b, c); }
static int front_slps(void *a, void *b, void *c) { return unseen ? kept("slps") : SLPSSetFrontProcessWithOptions(a, b, c); }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
static OSStatus front_with(const ProcessSerialNumber *it, OptionBits how) { return unseen ? kept("with") : SetFrontProcessWithOptions(it, how); }
static OSErr front_plain(const ProcessSerialNumber *it) { return unseen ? kept("plain") : SetFrontProcess(it); }

__attribute__((used, section("__DATA,__interpose"))) static struct { const void *ours, *theirs; } swaps[] = {
    {(void *)front_info, (void *)SLSSetFrontProcessWithInfo},
    {(void *)front_cps, (void *)CPSSetFrontProcessWithOptions},
    {(void *)front_slps, (void *)SLPSSetFrontProcessWithOptions},
    {(void *)front_with, (void *)SetFrontProcessWithOptions},
    {(void *)front_plain, (void *)SetFrontProcess},
    {(void *)takes, (void *)RegisterEventHotKey},
    {(void *)gives, (void *)UnregisterEventHotKey},
    {(void *)may, (void *)CGPreflightScreenCaptureAccess},
    {(void *)asks, (void *)CGRequestScreenCaptureAccess},
};
#pragma clang diagnostic pop

static void hotkey(void) {
    EventRef it;
    CreateEvent(NULL, kEventClassKeyboard, kEventHotKeyPressed, GetCurrentEventTime(), kEventAttributeNone, &it);
    SetEventParameter(it, kEventParamDirectObject, typeEventHotKeyID, sizeof keys, &keys);
    fprintf(stderr, "HOTKEY %f\n", CACurrentMediaTime());
    SendEventToEventTarget(it, GetApplicationEventTarget());
    ReleaseEvent(it);
}

static NSView *web(NSView *v) {
    if ([v isKindOfClass:NSClassFromString(@"WKWebView")] && !v.hiddenOrHasHiddenAncestor && v.frame.size.width > 100) return v;
    for (NSView *it in v.subviews) { NSView *found = web(it); if (found) return found; }
    return nil;
}

// Every page that lies in the window, with its address and its place from the upper left corner.
static void lies(NSView *v, NSView *root, NSMutableArray *all) {
    if (v.hidden) return;
    if ([v isKindOfClass:NSClassFromString(@"WKWebView")] && v.frame.size.width > 1) {
        NSRect r = [v convertRect:v.bounds toView:root];
        CGFloat top = root.flipped ? r.origin.y : root.bounds.size.height - NSMaxY(r);
        [all addObject:@{@"url": [[v valueForKey:@"URL"] absoluteString] ?: @"", @"at": @[@(round(r.origin.x)), @(round(top)), @(round(r.size.width)), @(round(r.size.height))]}];
    }
    for (NSView *it in v.subviews) lies(it, root, all);
}

@interface NovaFollows : NSObject
@property NSView *root;
@property NSArray *last;
@end

@implementation NovaFollows
- (void)step:(CADisplayLink *)link {
    NSMutableArray *all = [NSMutableArray new];
    lies(self.root, self.root, all);
    if ([all isEqual:self.last]) return;
    self.last = all;
    NSData *said = [NSJSONSerialization dataWithJSONObject:all options:NSJSONWritingWithoutEscapingSlashes error:nil];
    fprintf(stderr, "LIES %f %s\n", CACurrentMediaTime(), [[NSString alloc] initWithData:said encoding:NSUTF8StringEncoding].UTF8String);
}
@end

static NSWindow *front;

// The engine gives a page its keys only in the window that has the keyboard, so for this program it has it now.
static void comes(NSWindow *w) {
    front = w;
    swap(NSWindow.class, @selector(isKeyWindow), ^BOOL(NSWindow *it) { return it == front; });
    swap(NSWindow.class, @selector(isMainWindow), ^BOOL(NSWindow *it) { return it == front; });
    swap(NSApplication.class, @selector(keyWindow), ^NSWindow *(NSApplication *a) { return front; });
    swap(NSApplication.class, @selector(mainWindow), ^NSWindow *(NSApplication *a) { return front; });
    swap(NSApplication.class, @selector(isActive), ^BOOL(NSApplication *a) { return YES; });
    // A key with Command goes to that window first and then to the menu, but one below the desktop would be passed over.
    swap(NSApplication.class, NSSelectorFromString(@"_keyWindow"), ^NSWindow *(NSApplication *a) { return front; });
    swap(NSWindow.class, NSSelectorFromString(@"_containedMenusAreEligibleForKeyEquivalents"), ^BOOL(NSWindow *it) { return it == front; });
    [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidBecomeKeyNotification object:w];
}

static NSWindow *paged(void) {
    NSWindow *w = nil;
    for (NSWindow *it in NSApp.windows) if (it.visible && it.canBecomeMainWindow && ![it.className containsString:@"Away"] && web(it.contentView).window == it) w = it;
    return w;
}

static NSPasteboard *board;

// Whoever asks for the clipboard of the system gets this one, the engine of the pages too, which asks by name.
static void boards(void) {
    board = [NSPasteboard pasteboardWithUniqueName];
    Class c = object_getClass(NSPasteboard.class);
    SEL named = @selector(pasteboardWithName:);
    NSPasteboard *(*gives)(id, SEL, NSString *) = (void *)method_getImplementation(class_getInstanceMethod(c, named));
    swap(c, @selector(generalPasteboard), ^NSPasteboard *(id it) { return board; });
    swap(c, named, ^NSPasteboard *(id it, NSString *name) { return [name isEqual:NSPasteboardNameGeneral] ? board : gives(it, named, name); });
    if (NSPasteboard.generalPasteboard != board || [NSPasteboard pasteboardWithName:NSPasteboardNameGeneral] != board) abort();
}

static NSString *quoted(id it) {
    return [[NSString alloc] initWithData:[NSJSONSerialization dataWithJSONObject:@[it ?: NSNull.null] options:0 error:nil] encoding:NSUTF8StringEncoding];
}

static void key(NSArray<NSString *> *p) {
    NSDictionary *held = @{@"cmd": @(NSEventModifierFlagCommand), @"shift": @(NSEventModifierFlagShift),
        @"ctrl": @(NSEventModifierFlagControl), @"alt": @(NSEventModifierFlagOption)};
    NSUInteger mods = 0;
    for (NSUInteger i = 3; i < p.count; i++) mods |= [held[p[i]] unsignedIntegerValue];
    NSDictionary *named = @{@"126": @0xf700, @"125": @0xf701, @"123": @0xf702, @"124": @0xf703, @"48": @9, @"36": @13};
    NSNumber *name = named[p[2]];
    if (p[2].intValue >= 123) mods |= NSEventModifierFlagFunction | NSEventModifierFlagNumericPad;
    for (int up = 0; up < 2; up++) {
        NSEvent *e;
        if (name) {
            // What reads arrows for a field answers only a program that is really in front when the system made them.
            NSString *letter = [NSString stringWithFormat:@"%C", name.unsignedShortValue];
            e = [NSEvent keyEventWithType:up ? NSEventTypeKeyUp : NSEventTypeKeyDown location:NSZeroPoint modifierFlags:mods
                timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:front.windowNumber context:nil characters:letter
                charactersIgnoringModifiers:letter isARepeat:NO keyCode:p[2].intValue];
        } else {
            // The system writes a letter itself: a menu does not know one with Shift that somebody made up. Nobody else gets it.
            CGEventRef c = CGEventCreateKeyboardEvent(NULL, (CGKeyCode)p[2].intValue, !up);
            CGEventSetFlags(c, (CGEventFlags)mods);
            // 51 is the number of the window: a key of the system belongs to the one that has the keyboard.
            CGEventSetIntegerValueField(c, (CGEventField)51, front.windowNumber);
            CGEventSetTimestamp(c, clock_gettime_nsec_np(CLOCK_UPTIME_RAW));
            e = [NSEvent eventWithCGEvent:c];
            CFRelease(c);
        }
        // As when the system's own line of events gives it.
        ((void (*)(id, SEL, id))objc_msgSend)(NSApp, NSSelectorFromString(@"_setCurrentEvent:"), e);
        [NSApp sendEvent:e];
    }
    // Ctrl or Command is let go, and the window has to hear that.
    if (mods) [NSApp sendEvent:[NSEvent keyEventWithType:NSEventTypeFlagsChanged location:NSZeroPoint modifierFlags:0
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:front.windowNumber context:nil characters:@""
        charactersIgnoringModifiers:@"" isARepeat:NO keyCode:mods & NSEventModifierFlagControl ? 59 : 55]];
    fprintf(stderr, "PRESSED with %s\n", object_getClassName(front.firstResponder));
}

static void quit(NSString *where) {
    NSWindow *w = paged();
    if (!w || ![where isEqual:@"page"]) w = window();
    if ([where isEqual:@"small"]) for (NSWindow *it in NSApp.windows) if ([it isKindOfClass:NSPanel.class] && it.canBecomeKeyWindow && it.visible) w = it;
    if ([where isEqual:@"page"]) [w makeFirstResponder:web(w.contentView)];
    if ([where isEqual:@"sheet"]) {
        NSAlert *asks = [NSAlert new];
        asks.messageText = @"A site asks for a name and a password.";
        [asks beginSheetModalForWindow:w completionHandler:^(NSModalResponse how) {}];
        w = asks.window;
    }
    comes(w);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 2), dispatch_get_main_queue(), ^{
        fprintf(stderr, "QUIT %f %s, the keyboard was with %s\n", CACurrentMediaTime(), object_getClassName(w), object_getClassName(w.firstResponder));
        [NSApp sendEvent:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:NSEventModifierFlagCommand
            timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.windowNumber context:nil characters:@"q"
            charactersIgnoringModifiers:@"q" isARepeat:NO keyCode:12]];
    });
}

// What the system put together of the window and of the pages in it. A program may look at its own windows.
static void glass(NSWindow *w, NSPoint at) {
    CGImageRef (*takes)(CGRect, uint32_t, uint32_t, uint32_t) = dlsym(RTLD_DEFAULT, "CGWindowListCreateImage");
    CGFloat high = NSScreen.screens.firstObject.frame.size.height;
    CGRect it = CGRectMake(w.frame.origin.x + at.x, high - NSMaxY(w.frame) + at.y, 1, 1);
    uint32_t number = (uint32_t)w.windowNumber;
    if (!takes) { fprintf(stderr, "GLASS none\n"); return; }
    [NSThread detachNewThreadWithBlock:^{
        CGColorSpaceRef colors = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        uint32_t last = 1;
        for (;;) @autoreleasepool {
            // 8: this window alone. 1: without its frame.
            CGImageRef shot = takes(it, 8, number, 1);
            uint8_t dot[4] = {0};
            CGContextRef into = CGBitmapContextCreate(dot, 1, 1, 8, 4, colors, kCGImageAlphaPremultipliedLast);
            if (shot) CGContextDrawImage(into, CGRectMake(0, 0, 1, 1), shot);
            CGContextRelease(into);
            uint32_t now = dot[0] << 16 | dot[1] << 8 | dot[2];
            if (now != last) fprintf(stderr, "GLASS %.1f %06x\n", NSDate.date.timeIntervalSince1970 * 1000, last = now);
            if (shot) CGImageRelease(shot);
            usleep(3000);
        }
    }];
}

// What the system would open on the screen.

static NSMutableDictionary<NSString *, NSString *> *next;
static NSMutableArray<NSString *> *left;
static NSUInteger held;

static NSString *takes_next(NSString *what) {
    NSString *it = next[what];
    [next removeObjectForKey:what];
    return it;
}

static void says(const char *what, id it) { fprintf(stderr, "%s %s\n", what, quoted(it).UTF8String); }

// The lines of a menu, and a press on the one that the walk named before.
static void menu(NSMenu *m) {
    [m update];
    NSMutableArray *lines = [NSMutableArray new];
    for (NSMenuItem *it in m.itemArray) if (!it.separatorItem && !it.hidden) [lines addObject:it.title];
    says("MENU", lines);
    NSString *want = takes_next(@"menu");
    NSInteger at = want ? [m indexOfItemWithTitle:want] : -1;
    if (at >= 0) [m performActionForItemAtIndex:at];
}

static NSEventModifierFlags mods(NSArray<NSString *> *p, NSUInteger from) {
    NSDictionary *all = @{@"cmd": @(NSEventModifierFlagCommand), @"shift": @(NSEventModifierFlagShift),
        @"ctrl": @(NSEventModifierFlagControl), @"alt": @(NSEventModifierFlagOption)};
    NSUInteger got = 0;
    for (NSUInteger i = from; i < p.count; i++) got |= [all[p[i]] unsignedIntegerValue];
    return got;
}

static void opens_nothing(void) {
    next = [NSMutableDictionary new];
    left = [NSMutableArray new];
    swap(object_getClass(NSMenu.class), @selector(popUpContextMenu:withEvent:forView:), ^(id c, NSMenu *m, NSEvent *e, NSView *v) {
        [v willOpenMenu:m withEvent:e];
        menu(m);
    });
    swap(NSMenu.class, @selector(popUpMenuPositioningItem:atLocation:inView:), ^BOOL(NSMenu *m, id item, NSPoint at, NSView *v) { menu(m); return YES; });
    // A list of a page goes the short way, to what is behind a menu.
    SEL list = NSSelectorFromString(@"popUpMenu:atLocation:width:forView:withSelectedItem:withFont:withFlags:withOptions:");
    unsigned many = 0;
    Class *all = objc_copyClassList(&many);
    for (unsigned i = 0; i < many; i++) {
        // Only its own list is read: to ask a class wakes it, and some of the system end the program then.
        unsigned count = 0;
        Method *own = class_copyMethodList(all[i], &count);
        for (unsigned n = 0; n < count; n++)
            if (method_getName(own[n]) == list) method_setImplementation(own[n], imp_implementationWithBlock(^(id it, NSMenu *m) { menu(m); }));
        free(own);
    }
    free(all);
    swap(NSSavePanel.class, @selector(beginSheetModalForWindow:completionHandler:), ^(NSSavePanel *it, NSWindow *w, void (^done)(NSModalResponse)) {
        BOOL opens = [it isKindOfClass:NSOpenPanel.class];
        says("CHOOSES", @{@"many": @(opens && ((NSOpenPanel *)it).allowsMultipleSelection), @"name": it.nameFieldStringValue ?: @""});
        dispatch_async(dispatch_get_main_queue(), ^{ done(next[@"file"] ? NSModalResponseOK : NSModalResponseCancel); [next removeObjectForKey:@"file"]; });
    });
    swap(NSOpenPanel.class, @selector(URLs), ^NSArray *(id it) { return next[@"file"] ? @[[NSURL fileURLWithPath:next[@"file"]]] : @[]; });
    swap(NSSavePanel.class, @selector(URL), ^NSURL *(id it) { return next[@"file"] ? [NSURL fileURLWithPath:next[@"file"]] : nil; });
    swap(NSAlert.class, @selector(beginSheetModalForWindow:completionHandler:), ^(NSAlert *it, NSWindow *w, void (^done)(NSModalResponse)) {
        says("SAYS", it.messageText);
        BOOL yes = takes_next(@"answer").boolValue;
        dispatch_async(dispatch_get_main_queue(), ^{ done(yes ? NSAlertFirstButtonReturn : NSAlertSecondButtonReturn); });
    });
    swap(NSPopover.class, @selector(showRelativeToRect:ofView:preferredEdge:), ^(id it, NSRect r, NSView *v, NSRectEdge e) { says("POPS", NSStringFromClass([it class])); });
    swap(NSWindow.class, @selector(addChildWindow:ordered:), ^(NSWindow *w, NSWindow *child, NSWindowOrderingMode how) { says("POPS", NSStringFromClass(child.class)); });
    // The whole screen is the person's. The window that wants it hears that it has it.
    for (NSString *it in @[@"enterFullScreenMode:", @"exitFullScreenMode:"]) {
        BOOL in = [it hasPrefix:@"enter"];
        swap(NSWindow.class, NSSelectorFromString(it), ^(NSWindow *w, id by) {
            fprintf(stderr, in ? "FILLS\n" : "EMPTIES\n");
            dispatch_async(dispatch_get_main_queue(), ^{
                NSNotification *n = [NSNotification notificationWithName:@"" object:w];
                if (in) [w.delegate windowDidEnterFullScreen:n]; else [w.delegate windowDidExitFullScreen:n];
            });
        });
    }
    swap(NSWindow.class, @selector(toggleFullScreen:), ^(NSWindow *w, id by) { fprintf(stderr, "FILLS\n"); });
    swap(NSWorkspace.class, @selector(openURL:), ^BOOL(id w, NSURL *to) { [left addObject:to.absoluteString]; return YES; });
    // Nobody listens and nobody looks: this Mac has let Nova, and the walk says no to the page.
    Class ear = NSClassFromString(@"AVCaptureDevice");
    if (ear) swap(object_getClass(ear), NSSelectorFromString(@"authorizationStatusForMediaType:"), ^NSInteger(id c, id what) { return 3; });
    NSInteger (*button)(id, SEL) = (void *)method_getImplementation(class_getInstanceMethod(NSEvent.class, @selector(buttonNumber)));
    swap(NSEvent.class, @selector(buttonNumber), ^NSInteger(NSEvent *e) {
        return e.type == NSEventTypeOtherMouseDown || e.type == NSEventTypeOtherMouseUp ? 2 : button(e, @selector(buttonNumber));
    });
    // Whether two fingers go back is a setting of the person, and the engine asks it of the program in front.
    swap(object_getClass(NSEvent.class), @selector(isSwipeTrackingFromScrollEventsEnabled), ^BOOL(id c) { return YES; });
    // From here on the system follows the fingers on the pad itself. There are none, so it is told that they went all the way.
    swap(NSEvent.class, @selector(trackSwipeEventWithOptions:dampenAmountThresholdMin:max:usingHandler:),
        ^(NSEvent *e, NSEventSwipeTrackingOptions how, CGFloat min, CGFloat max, void (^tell)(CGFloat, NSEventPhase, BOOL, BOOL *)) {
            CGFloat way = e.scrollingDeltaX > 0 ? 1 : -1;
            tell = [tell copy];
            for (int n = 0; n <= 12; n++) dispatch_after(dispatch_time(DISPATCH_TIME_NOW, n * 25 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
                BOOL stop = NO;
                tell(way * MIN(n, 10) / 10.0, n == 0 ? NSEventPhaseBegan : n < 11 ? NSEventPhaseChanged : NSEventPhaseEnded, n == 12, &stop);
            });
        });
    swap(object_getClass(NSEvent.class), @selector(pressedMouseButtons), ^NSUInteger(id c) { return held; });
}

static void point(NSWindow *w, NSArray<NSString *> *p) {
    NSArray *names = @[@"down", @"up", @"drag", @"move", @"rdown", @"rup", @"mdown", @"mup"];
    const NSEventType types[] = {NSEventTypeLeftMouseDown, NSEventTypeLeftMouseUp, NSEventTypeLeftMouseDragged, NSEventTypeMouseMoved,
        NSEventTypeRightMouseDown, NSEventTypeRightMouseUp, NSEventTypeOtherMouseDown, NSEventTypeOtherMouseUp};
    NSUInteger which = [names indexOfObject:p[1]];
    if (which == NSNotFound) return;
    NSUInteger bit = which < 3 ? 1 : which < 4 ? 0 : which < 6 ? 2 : 4;
    if ([p[1] hasSuffix:@"up"]) held &= ~bit; else held |= bit;
    NSEvent *e = [NSEvent mouseEventWithType:types[which] location:NSMakePoint(p[2].doubleValue, w.contentView.frame.size.height - p[3].doubleValue)
        modifierFlags:mods(p, 5) timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.windowNumber context:nil eventNumber:0
        clickCount:p.count > 4 ? p[4].intValue : 1 pressure:1];
    // The window itself passes nothing on while another program is really in front. So the view under the hand gets it, and keeps
    // it until it is let go, as the window does.
    static NSView *has;
    BOOL up = [p[1] hasSuffix:@"up"], drags = which == 2;
    if (!has || !(up || drags)) has = [w.contentView.superview hitTest:e.locationInWindow];
    const SEL does[] = {@selector(mouseDown:), @selector(mouseUp:), @selector(mouseDragged:), @selector(mouseMoved:),
        @selector(rightMouseDown:), @selector(rightMouseUp:), @selector(otherMouseDown:), @selector(otherMouseUp:)};
    if ([p[1] hasSuffix:@"down"] && [has acceptsFirstResponder] && w.firstResponder != has) [w makeFirstResponder:has];
    ((void (*)(id, SEL, id))objc_msgSend)(has, does[which], e);
    if (up) has = nil;
}

// A file in the hand of the person, over the window.
@interface NovaDrag : NSObject <NSDraggingInfo>
@property NSWindow *over;
@property NSPoint at;
@property NSPasteboard *has;
@end

@implementation NovaDrag
@synthesize draggingFormation, animatesToDestination, numberOfValidItemsForDrop, springLoadingHighlight;
- (NSWindow *)draggingDestinationWindow { return self.over; }
- (NSDragOperation)draggingSourceOperationMask { return NSDragOperationCopy | NSDragOperationGeneric | NSDragOperationLink; }
- (NSPoint)draggingLocation { return self.at; }
- (NSPoint)draggedImageLocation { return self.at; }
- (NSImage *)draggedImage { return nil; }
- (NSPasteboard *)draggingPasteboard { return self.has; }
- (id)draggingSource { return nil; }
- (NSInteger)draggingSequenceNumber { return 7; }
- (void)slideDraggedImageTo:(NSPoint)p {}
- (NSArray *)namesOfPromisedFilesDroppedAtDestination:(NSURL *)to { return @[]; }
- (void)enumerateDraggingItemsWithOptions:(NSDraggingItemEnumerationOptions)o forView:(NSView *)v classes:(NSArray<Class> *)c searchOptions:(NSDictionary *)s usingBlock:(void (^)(NSDraggingItem *, NSInteger, BOOL *))b {}
- (void)resetSpringLoading {}
@end

// The view that the system gives it to: the topmost one there that takes such things. Whether it answers a press says nothing here.
static NSView *takes_drops(NSView *v, NSPoint at) {
    if (v.hidden || !NSPointInRect([v convertPoint:at fromView:nil], v.bounds)) return nil;
    for (NSView *it in v.subviews.reverseObjectEnumerator) { NSView *found = takes_drops(it, at); if (found) return found; }
    return v.registeredDraggedTypes.count ? v : nil;
}

static void drop(NSWindow *w, NSPoint at, NSString *path) {
    NovaDrag *it = [NovaDrag new];
    it.over = w; it.at = at; it.has = [NSPasteboard pasteboardWithUniqueName];
    [it.has writeObjects:@[[NSURL fileURLWithPath:path]]];
    [it.has addTypes:@[@"NSFilenamesPboardType"] owner:nil];
    [it.has setPropertyList:@[path] forType:@"NSFilenamesPboardType"];
    NSView *to = takes_drops(w.contentView, at);
    __block int left = 12;
    __block NSDragOperation may = [to draggingEntered:it];
    // The page says a moment later what it would do with it.
    [NSTimer scheduledTimerWithTimeInterval:0.05 repeats:YES block:^(NSTimer *t) {
        if (left--) { may = [to draggingUpdated:it]; return; }
        [t invalidate];
        BOOL took = may != NSDragOperationNone && [to prepareForDragOperation:it] && [to performDragOperation:it];
        if (took) [to concludeDragOperation:it]; else [to draggingExited:it];
        says("DROPPED", @[NSStringFromClass(to.class) ?: @"", @(took)]);
    }];
}

static NSString *answers;

static void answer(id it) {
    [[NSJSONSerialization dataWithJSONObject:it options:0 error:nil] writeToFile:answers atomically:YES];
}

static void walks(id it, void (^each)(id it, NSArray *names)) {
    NSMutableArray *names = [NSMutableArray new];
    for (NSString *what in @[@"accessibilityTitle", @"accessibilityLabel", @"accessibilityValue", @"accessibilityPlaceholderValue"]) {
        id said = [it respondsToSelector:NSSelectorFromString(what)] ? [it valueForKey:what] : nil;
        if ([said isKindOfClass:NSString.class] && [said length] && ![names containsObject:said]) [names addObject:said];
    }
    each(it, names);
    for (id child in [it respondsToSelector:@selector(accessibilityChildren)] ? [it accessibilityChildren] : nil) walks(child, each);
}

static void act(NSArray<NSString *> *p) {
    NSString *rest = [[p subarrayWithRange:NSMakeRange(1, p.count - 1)] componentsJoinedByString:@" "];
    if ([p[0] isEqual:@"names"]) {
        NSMutableArray *all = [NSMutableArray new];
        walks(window().contentView, ^(id it, NSArray *names) { [all addObjectsFromArray:names]; });
        return answer(all);
    }
    if ([p[0] isEqual:@"does"]) {
        __block id whole = nil, begins = nil;
        walks(window().contentView, ^(id it, NSArray *names) {
            // A switch and the words beside it have one name. Words take no press, and say so only when they are asked.
            if (![it respondsToSelector:@selector(accessibilityPerformPress)]) return;
            if ([it respondsToSelector:@selector(isAccessibilitySelectorAllowed:)] && ![it isAccessibilitySelectorAllowed:@selector(accessibilityPerformPress)]) return;
            for (NSString *name in names) {
                if (!whole && [name isEqual:rest]) whole = it;
                if (!begins && [name hasPrefix:rest]) begins = it;
            }
        });
        return answer(@[@([whole ?: begins accessibilityPerformPress])]);
    }
    if ([p[0] isEqual:@"types"]) {
        id to = (front ?: window()).firstResponder;
        BOOL can = [to respondsToSelector:@selector(insertText:replacementRange:)];
        if (can) [to insertText:rest replacementRange:NSMakeRange(NSNotFound, 0)];
        return answer(@[@(can)]);
    }
    if ([p[0] isEqual:@"quit"]) return quit(p[1]);
    if ([p[0] isEqual:@"hotkey"]) return hotkey();
    if ([p[0] isEqual:@"sign"]) {
        static NSWindow *bar;
        if (!bar) bar = [[NSClassFromString(@"NSStatusBarWindow") alloc] initWithContentRect:NSMakeRect(0, 0, 30, 22) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        fprintf(stderr, "SIGN %s\n", object_getClassName(bar));
        return [NSApp sendEvent:mouse(bar, NSEventTypeLeftMouseDown, NSMakePoint(5, 5))];
    }
    if ([p[0] isEqual:@"front"]) return comes(paged() ?: window());
    if ([p[0] isEqual:@"press"]) return key(p);
    if ([p[0] isEqual:@"js"]) {
        // A film in the whole screen has taken the page along.
        static __weak id last;
        id page = web(paged().contentView) ?: last;
        last = page;
        NSString *ask = [[p subarrayWithRange:NSMakeRange(1, p.count - 1)] componentsJoinedByString:@" "];
        if (!page) { fprintf(stderr, "JS [\"no page\"]\n"); return; }
        ((void (*)(id, SEL, id, id))objc_msgSend)(page, NSSelectorFromString(@"evaluateJavaScript:completionHandler:"), ask, ^(id it, NSError *why) {
            fprintf(stderr, "JS %s\n", quoted(why ? why.description : it).UTF8String);
        });
        return;
    }
    if ([p[0] isEqual:@"next"]) { next[p[1]] = [[p subarrayWithRange:NSMakeRange(2, p.count - 2)] componentsJoinedByString:@" "]; return; }
    if ([p[0] isEqual:@"leaves"]) return says("LEFT", left);
    if ([p[0] isEqual:@"board"]) {
        if (p.count > 1) [board clearContents];
        if (p.count > 2) [board setString:[[p subarrayWithRange:NSMakeRange(2, p.count - 2)] componentsJoinedByString:@" "] forType:NSPasteboardTypeString];
        NSDictionary *has = @{@"times": @(board.changeCount), @"text": [board stringForType:NSPasteboardTypeString] ?: @"", @"html": [board stringForType:NSPasteboardTypeHTML] ?: @""};
        fprintf(stderr, "BOARD %s\n", quoted(has).UTF8String);
        return;
    }
    if ([p[0] isEqual:@"see"]) { sees = p[1].intValue; return; }
    if ([p[0] isEqual:@"dock"]) {
        fprintf(stderr, "DOCK %f\n", CACurrentMediaTime());
        if ([NSApp.delegate respondsToSelector:@selector(applicationShouldHandleReopen:hasVisibleWindows:)]) [NSApp.delegate applicationShouldHandleReopen:NSApp hasVisibleWindows:NO];
        return;
    }
    NSWindow *w = window();
    if ([p[0] isEqual:@"times"]) {
        NSString *ask = @"(()=>{const n=performance.getEntriesByType('navigation')[0],p=performance.getEntriesByName('first-contentful-paint')[0],at=performance.timeOrigin;"
            "return JSON.stringify({at:location.href,from:at,sent:n.requestStart,byte:n.responseStart,drawn:p?p.startTime:0,words:n.domContentLoadedEventEnd,loaded:n.loadEventEnd,kind:n.nextHopProtocol,turns:n.redirectCount,big:n.decodedBodySize,name:navigator.userAgent.slice(-24),"
            "parts:performance.getEntriesByType('resource').length,frames:frames.length,length:document.documentElement.outerHTML.length})})()";
        void (^says)(id, NSError *) = ^(id said, NSError *why) { fprintf(stderr, "TIMES %s\n", [said isKindOfClass:NSString.class] ? [said UTF8String] : "{}"); };
        ((void (*)(id, SEL, id, id))objc_msgSend)(web(w.contentView), NSSelectorFromString(@"evaluateJavaScript:completionHandler:"), ask, says);
        return;
    }
    if ([p[0] isEqual:@"close"]) return [w performClose:nil];
    if ([p[0] isEqual:@"follow"]) {
        NovaFollows *it = [NovaFollows new];
        it.root = w.contentView;
        return [[it.root displayLinkWithTarget:it selector:@selector(step:)] addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
    }
    if (!w || p.count < 3) return;
    if ([p[0] isEqual:@"glass"]) return glass(w, NSMakePoint(p[1].doubleValue, p[2].doubleValue));
    if ([p[0] isEqual:@"chord"]) return chord(w, p);
    if ([p[0] isEqual:@"mouse"]) return point(w, p);
    NSPoint at = NSMakePoint(p[1].doubleValue, w.contentView.frame.size.height - p[2].doubleValue);
    NSView *there = [w.contentView hitTest:at];
    if ([p[0] isEqual:@"drop"]) return drop(w, at, [[p subarrayWithRange:NSMakeRange(3, p.count - 3)] componentsJoinedByString:@" "]);
    if ([@[@"fingers", @"hand", @"swipe", @"pinch"] containsObject:p[0]]) {
        NovaSteps *steps = [NovaSteps new];
        steps.there = there; steps.at = at; steps.by = p[3].intValue; steps.times = p[4].intValue; steps.hand = [p[0] isEqual:@"hand"];
        steps.across = [p[0] isEqual:@"swipe"]; steps.pinches = [p[0] isEqual:@"pinch"];
        [[there displayLinkWithTarget:steps selector:@selector(step:)] addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
        return;
    }
    if ([p[0] isEqual:@"wheel"]) {
        CGEventRef c = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 1, p[3].intValue);
        [there scrollWheel:scrolls(c, at)];
        return;
    }
    for (int up = 0; up < 2; up++) {
        NSEvent *e = mouse(w, up ? NSEventTypeLeftMouseUp : NSEventTypeLeftMouseDown, at);
        if (up) [there mouseUp:e]; else [there mouseDown:e];
    }
}

// Rust ends the program at a thrown exception and does not say which.
static objc_exception_preprocessor thrown_before;
static id thrown(id it) {
    if ([it isKindOfClass:NSException.class]) fprintf(stderr, "THROWN %s\n%s\n", [it reason].UTF8String, [[NSThread.callStackSymbols componentsJoinedByString:@"\n"] UTF8String]);
    return thrown_before ? thrown_before(it) : it;
}

static void letter(NSWindow *w, double at) {
    static BOOL took;
    id to = w.firstResponder;
    if (took || ![to respondsToSelector:@selector(insertText:replacementRange:)]) return;
    NSUInteger was = [to selectedRange].location;
    [to insertText:@"x" replacementRange:NSMakeRange(NSNotFound, 0)];
    NSUInteger is = [to selectedRange].location;
    took = is == was + 1;
    if (took) fprintf(stderr, "TAKES %d %f\n", getpid(), at);
}

__attribute__((constructor)) static void begin(void) {
    thrown_before = objc_setExceptionPreprocessor(thrown);
    const char *pipe = getenv("NOVA_UNSEEN_PIPE");
    if (!pipe) return;
    // It has begun, and stands still until this file is gone.
    for (const char *waits = getenv("NOVA_UNSEEN_WAITS"); waits && !access(waits, F_OK);) usleep(10000);
    NSString *path = @(pipe);
    if ([path hasSuffix:@"/"]) {
        path = [path stringByAppendingFormat:@"%d", getpid()];
        answers = [path stringByAppendingString:@".says"];
        mkfifo(path.fileSystemRepresentation, 0600);
    }
    // What Nova starts is not to have it, unless a walk waits for another Nova from there: nobody must see that one either.
    if (!getenv("NOVA_UNSEEN_CHILDREN")) {
        unsetenv("NOVA_UNSEEN_PIPE");
        unsetenv("DYLD_INSERT_LIBRARIES");
    }
    unseen = YES;
    // The system gives a program with a picture in the Dock the keyboard as soon as it has begun, before that program can say
    // that it wants none. So it hears it from what the program says about itself.
    CFDictionarySetValue((CFMutableDictionaryRef)CFBundleGetInfoDictionary(CFBundleGetMainBundle()), CFSTR("LSUIElement"), CFSTR("1"));
    // A walk is red when somebody's keyboard went to it all the same.
    [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidBecomeActiveNotification object:nil queue:nil usingBlock:^(NSNotification *it) {
        fprintf(stderr, "TOOK THE KEYBOARD %d %f\n", getpid(), CACurrentMediaTime());
    }];
    // A Nova that another one starts says nothing to whoever began the walk.
    if (getenv("NOVA_UNSEEN_LOG")) setvbuf(freopen(getenv("NOVA_UNSEEN_LOG"), "a", stderr), NULL, _IONBF, 0);
    if (getenv("NOVA_UNSEEN_SEES")) sees = atoi(getenv("NOVA_UNSEEN_SEES"));
    if (getenv("NOVA_UNSEEN_DRAWS")) {
        fprintf(stderr, "BEGAN %d %f %s\n", getpid(), CACurrentMediaTime(), [[NSProcessInfo.processInfo.arguments componentsJoinedByString:@" "] UTF8String]);
        // The kit shows a picture as what a layer in the window's own holds, and the screen has it at its next refresh.
        SEL set = @selector(setContents:);
        void (*sets)(id, SEL, id) = (void *)method_getImplementation(class_getInstanceMethod(CALayer.class, set));
        swap(CALayer.class, set, ^(CALayer *layer, id picture) {
            sets(layer, set, picture);
            CALayer *over = layer.superlayer;
            if (!picture || ![over isKindOfClass:CAMetalLayer.class]) return;
            double at = CACurrentMediaTime();
            dispatch_async(dispatch_get_main_queue(), ^{
                NSWindow *w = [over.delegate isKindOfClass:NSView.class] ? ((NSView *)over.delegate).window : nil;
                fprintf(stderr, "SHOWN %ld %f\n", (long)w.windowNumber, at);
                if (getenv("NOVA_UNSEEN_LETTER")) letter(w, at);
            });
        });
    }
    if (getenv("NOVA_UNSEEN_STAYS")) {
        // The system fetches pages in a program of its own, which no cage around Nova holds.
        Class page = NSClassFromString(@"WKWebView");
        SEL load = NSSelectorFromString(@"loadRequest:");
        id (*loads)(id, SEL, NSURLRequest *) = (void *)method_getImplementation(class_getInstanceMethod(page, load));
        swap(page, load, ^id(id it, NSURLRequest *asked) {
            if (asked.URL.host.length && ![@[@"127.0.0.1", @"localhost"] containsObject:asked.URL.host]) { fprintf(stderr, "KEPT IN %s\n", asked.URL.host.UTF8String); return nil; }
            return loads(it, load, asked);
        });
    }
    boards();
    if (getenv("NOVA_UNSEEN_ASKS")) opens_nothing();
    Class win = NSWindow.class, app = NSApplication.class;
    swap(app, @selector(hide:), ^(id a, id by) { fprintf(stderr, "HIDES\n"); });
    swap(win, @selector(performMiniaturize:), ^(id w, id by) { fprintf(stderr, "FOLDS\n"); });
    swap(win, @selector(miniaturize:), ^(id w, id by) { fprintf(stderr, "FOLDS\n"); });
    Class prints = NSClassFromString(@"NSConcretePrintOperation") ?: NSPrintOperation.class;
    swap(prints, @selector(runOperationModalForWindow:delegate:didRunSelector:contextInfo:), ^(id it, id w, id to, SEL then, void *with) { fprintf(stderr, "PRINTS\n"); });
    swap(prints, @selector(runOperation), ^BOOL(id it) { fprintf(stderr, "PRINTS\n"); return YES; });
    SEL back = @selector(orderBack:);
    void (*orders)(id, SEL, id) = (void *)method_getImplementation(class_getInstanceMethod(win, back));
    void (^shows)(NSWindow *) = ^(NSWindow *w) {
        hides(w);
        orders(w, back, nil);
        fprintf(stderr, "WINDOW %ld %d %f\n", (long)w.windowNumber, getpid(), CACurrentMediaTime());
    };
    swap(win, @selector(makeKeyAndOrderFront:), ^(NSWindow *w, id by) { shows(w); });
    swap(win, @selector(orderFront:), ^(NSWindow *w, id by) { shows(w); });
    swap(win, @selector(orderFrontRegardless), ^(NSWindow *w) { shows(w); });
    // Behind a locked screen no picture ever comes, so there it has to know that nobody can see it.
    // With `seen` a walk that takes no picture has its pages where they are for a person.
    const char *locked = getenv("NOVA_UNSEEN_LOCKED") ?: "";
    if (!*locked || !strcmp(locked, "seen")) swap(win, @selector(occlusionState), ^NSWindowOcclusionState(NSWindow *w) { return NSWindowOcclusionStateVisible; });
    // The system gives no refresh there either, and a letter that a walk types waits for one.
    if (!strcmp(locked, "draws") || !strcmp(locked, "seen")) {
        // The display link's target stays at zero while locked. Without a new target the frame limiter skips idle updates.
        const double interval = 1.0 / 60;
        swap(NSClassFromString(@"CADisplayLink"), @selector(targetTimestamp), ^double(id link) { return CACurrentMediaTime() + interval; });
        dispatch_async(dispatch_get_main_queue(), ^{
            [NSTimer scheduledTimerWithTimeInterval:interval repeats:YES block:^(NSTimer *t) {
                for (NSWindow *w in NSApp.windows) ticks(w.contentView);
            }];
        });
    }
    swap(app, @selector(activateIgnoringOtherApps:), ^(id a, BOOL on) {});
    swap(app, NSSelectorFromString(@"activate"), ^(id a) {});
    SEL policy = @selector(setActivationPolicy:);
    BOOL (*sets)(id, SEL, NSApplicationActivationPolicy) = (void *)method_getImplementation(class_getInstanceMethod(app, policy));
    swap(app, policy, ^BOOL(id a, NSApplicationActivationPolicy p) { return sets(a, policy, NSApplicationActivationPolicyAccessory); });
    [NSThread detachNewThreadWithBlock:^{
        FILE *in = fopen(path.fileSystemRepresentation, "r+");
        char line[4096];
        while (in && fgets(line, sizeof line, in)) {
            NSString *words = [@(line) stringByTrimmingCharactersInSet:NSCharacterSet.newlineCharacterSet];
            dispatch_async(dispatch_get_main_queue(), ^{ act([words componentsSeparatedByString:@" "]); });
        }
    }];
}
