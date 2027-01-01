// A made-up program that writes down what is really done to it: specimen <log> <title> [seen|drawn|twins|drawn twins]
// "drawn" is as without a word, but its window has its colours, so that a picture of it can be looked at. SIGUSR1 starts and
// stops something that moves in it, SIGUSR2 puts it into the Dock and back, SIGINFO takes it to another desktop
// when there is one, and else off this one. "twins": right over it lies another window with the
// same name, whose only button says "twin save".
// Without "seen" nobody sees it: its window has no colour, lies outside of every screen and takes no press.
#import <Cocoa/Cocoa.h>

// Not in any header: which desktops there are, and moving a window of this program to one that nobody is at.
extern int CGSMainConnectionID(void);
extern CFArrayRef CGSCopyManagedDisplaySpaces(int);
extern void CGSMoveWindowsToManagedSpace(int, CFArrayRef, uint64_t);

static void leaves(NSWindow *window) {
    int me = CGSMainConnectionID();
    for (NSDictionary *screen in CFBridgingRelease(CGSCopyManagedDisplaySpaces(me)))
        for (NSDictionary *it in screen[@"Spaces"])
            if (![it[@"id64"] isEqual:screen[@"Current Space"][@"id64"]] && [it[@"type"] intValue] == 0)
                return CGSMoveWindowsToManagedSpace(me, (__bridge CFArrayRef) @[@(window.windowNumber)], [it[@"id64"] unsignedLongLongValue]);
    [window orderOut:nil];
}

static FILE *out;
static void did(NSString *what) { fprintf(out, "%s\n", what.UTF8String); fflush(out); }

// The system pulls a window with a title back onto a screen.
@interface Away : NSWindow @end
@implementation Away
- (NSRect)constrainFrameRect:(NSRect)it toScreen:(NSScreen *)_ { return self.frame.origin.x > -5000 ? [super constrainFrameRect:it toScreen:_] : it; }
@end

@interface Shop : NSObject <NSTextFieldDelegate, NSTableViewDataSource, NSTableViewDelegate>
@property NSWindow *window;
@property NSTextField *said;
@end

@implementation Shop
- (void)save:(id)_ { did(@"save"); self.said.stringValue = @"Saved"; }
- (void)twin:(id)_ { did(@"twin save"); }
- (void)send:(id)_ { did(@"send"); }
- (void)menuSave:(id)_ { did(@"menu save"); }
- (void)remember:(NSButton *)it { did([NSString stringWithFormat:@"remember %ld", it.state]); }
- (void)country:(NSPopUpButton *)it { did([NSString stringWithFormat:@"country %@", it.titleOfSelectedItem]); }
- (void)loud:(NSSlider *)it { did([NSString stringWithFormat:@"loud %.0f", it.doubleValue]); }
- (void)entered:(NSTextField *)it { did([NSString stringWithFormat:@"entered %@", it.stringValue]); }
- (void)controlTextDidChange:(NSNotification *)it { did([NSString stringWithFormat:@"typed %@", [it.object stringValue]]); }
- (void)delete:(id)_ {
    NSAlert *asks = [NSAlert new];
    asks.messageText = @"Delete this entry? This cannot be undone.";
    [asks addButtonWithTitle:@"Yes, delete"];
    [asks addButtonWithTitle:@"Keep it"];
    asks.window.alphaValue = self.window.alphaValue;
    did(@"dialog");
    [asks beginSheetModalForWindow:self.window completionHandler:^(NSModalResponse how) {
        did(how == NSAlertFirstButtonReturn ? @"deleted" : @"kept");
    }];
}
- (NSInteger)numberOfRowsInTableView:(NSTableView *)_ { return 40; }
- (id)tableView:(NSTableView *)_ objectValueForTableColumn:(NSTableColumn *)__ row:(NSInteger)row { return [NSString stringWithFormat:@"Fruit %ld", row + 1]; }
- (void)tableViewSelectionDidChange:(NSNotification *)it { did([NSString stringWithFormat:@"fruit %ld", [it.object selectedRow] + 1]); }
@end

int main(int count, char **words) {
    @autoreleasepool {
        if (count < 3) return 2;
        out = fopen(words[1], "w");
        NSString *how = count > 3 ? @(words[3]) : @"";
        BOOL drawn = [how containsString:@"drawn"], seen = [how isEqual:@"seen"], twins = [how containsString:@"twins"];
        NSApplication *app = NSApplication.sharedApplication;
        app.activationPolicy = seen ? NSApplicationActivationPolicyRegular : NSApplicationActivationPolicyAccessory;
        // Light also on a dark Mac, so that a picture of it stands out in Nova.
        app.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
        Shop *shop = [Shop new];
        NSWindowStyleMask style = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable;
        NSWindow *window = [[Away alloc] initWithContentRect:NSMakeRect(300, 300, 420, 420) styleMask:style backing:NSBackingStoreBuffered defer:NO];
        window.title = @(words[2]);
        window.releasedWhenClosed = NO;
        window.animationBehavior = NSWindowAnimationBehaviorNone;
        shop.window = window;
        NSView *in = window.contentView;
        NSTextField *label = [NSTextField labelWithString:@"Name"], *name = [NSTextField new], *secret = [NSSecureTextField new];
        label.frame = NSMakeRect(20, 380, 60, 20);
        name.frame = NSMakeRect(90, 378, 200, 24);
        name.accessibilityTitleUIElement = label;
        name.delegate = shop, name.target = shop, name.action = @selector(entered:);
        secret.frame = NSMakeRect(90, 346, 200, 24);
        secret.placeholderString = @"Password", secret.stringValue = @"plum-tree";
        NSPopUpButton *country = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(90, 312, 200, 26) pullsDown:NO];
        [country addItemsWithTitles:@[@"Iceland", @"Norway", @"Portugal"]];
        country.accessibilityLabel = @"Country", country.target = shop, country.action = @selector(country:);
        NSButton *remember = [NSButton checkboxWithTitle:@"Remember me" target:shop action:@selector(remember:)];
        remember.frame = NSMakeRect(90, 284, 200, 20);
        NSSlider *loud = [NSSlider sliderWithValue:10 minValue:0 maxValue:100 target:shop action:@selector(loud:)];
        loud.frame = NSMakeRect(90, 254, 200, 24), loud.accessibilityLabel = @"Loud";
        NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(20, 90, 380, 150)];
        NSTableView *fruits = [NSTableView new];
        [fruits addTableColumn:[[NSTableColumn alloc] initWithIdentifier:@"fruit"]];
        fruits.headerView = nil, fruits.accessibilityLabel = @"Fruits";
        fruits.dataSource = shop, fruits.delegate = shop;
        scroll.documentView = fruits, scroll.hasVerticalScroller = YES;
        NSButton *save = [NSButton buttonWithTitle:@"Save" target:shop action:@selector(save:)];
        NSButton *send = [NSButton buttonWithTitle:@"Send to 3 people" target:shop action:@selector(send:)];
        NSButton *gone = [NSButton buttonWithTitle:@"Delete..." target:shop action:@selector(delete:)];
        NSButton *off = [NSButton buttonWithTitle:@"Later" target:shop action:@selector(save:)];
        off.enabled = NO;
        save.frame = NSMakeRect(20, 40, 80, 30), send.frame = NSMakeRect(100, 40, 150, 30), gone.frame = NSMakeRect(250, 40, 80, 30), off.frame = NSMakeRect(330, 40, 80, 30);
        shop.said = [NSTextField labelWithString:@"Not saved"];
        shop.said.frame = NSMakeRect(20, 12, 200, 20);
        for (NSView *it in @[label, name, secret, country, remember, loud, scroll, save, send, gone, off, shop.said]) [in addSubview:it];
        NSMenu *bar = [NSMenu new], *file = [[NSMenu alloc] initWithTitle:@"File"];
        [bar addItem:[NSMenuItem new]];
        bar.itemArray[0].submenu = [[NSMenu alloc] initWithTitle:@"Shop"];
        [bar addItem:[NSMenuItem new]];
        bar.itemArray[1].submenu = file;
        [file addItemWithTitle:@"Save as..." action:@selector(menuSave:) keyEquivalent:@"s"].target = shop;
        app.mainMenu = bar;
        if (seen) {
            [window makeKeyAndOrderFront:nil];
            [app activateIgnoringOtherApps:YES];
        } else {
            window.alphaValue = drawn, window.ignoresMouseEvents = YES;
            [window setFrameOrigin:NSMakePoint(-9000, -9000)];
            [window orderBack:nil];
        }
        NSWindow *twin = nil;
        if (twins) {
            twin = [[Away alloc] initWithContentRect:window.frame styleMask:style backing:NSBackingStoreBuffered defer:NO];
            twin.title = window.title, twin.releasedWhenClosed = NO, twin.animationBehavior = NSWindowAnimationBehaviorNone;
            twin.alphaValue = window.alphaValue, twin.ignoresMouseEvents = YES;
            NSButton *same = [NSButton buttonWithTitle:@"Save" target:shop action:@selector(twin:)];
            same.frame = NSMakeRect(20, 40, 80, 30);
            [twin.contentView addSubview:same];
            [twin setFrame:window.frame display:YES];
            [twin orderWindow:NSWindowAbove relativeTo:window.windowNumber];
            did([NSString stringWithFormat:@"twin is %ld", twin.windowNumber]);
        }
        did([NSString stringWithFormat:@"ready %ld", window.windowNumber]);
        __block NSTimer *moves = nil;
        signal(SIGUSR1, SIG_IGN), signal(SIGUSR2, SIG_IGN), signal(SIGINFO, SIG_IGN);
        dispatch_source_t one = dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, SIGUSR1, 0, dispatch_get_main_queue());
        dispatch_source_set_event_handler(one, ^{
            if (moves) { [moves invalidate]; moves = nil; return; }
            moves = [NSTimer scheduledTimerWithTimeInterval:1.0 / 60 repeats:YES block:^(NSTimer *_) {
                shop.said.stringValue = [NSString stringWithFormat:@"%.3f", NSProcessInfo.processInfo.systemUptime];
            }];
        });
        dispatch_resume(one);
        dispatch_source_t two = dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, SIGUSR2, 0, dispatch_get_main_queue());
        dispatch_source_set_event_handler(two, ^{ window.miniaturized ? [window deminiaturize:nil] : [window miniaturize:nil]; });
        dispatch_resume(two);
        dispatch_source_t three = dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, SIGINFO, 0, dispatch_get_main_queue());
        dispatch_source_set_event_handler(three, ^{ leaves(window); });
        dispatch_resume(three);
        // Whoever began it is gone: it goes too.
        dispatch_source_t end = dispatch_source_create(DISPATCH_SOURCE_TYPE_READ, 0, 0, dispatch_get_main_queue());
        dispatch_source_set_event_handler(end, ^{ exit(0); });
        if (!seen) dispatch_resume(end);
        [app run];
    }
}
