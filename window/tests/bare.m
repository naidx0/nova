// WebKit with nothing around it, for `first.py`: what a page costs before Nova adds anything.
//
//   clang -fobjc-arc -framework Cocoa -framework WebKit bare.m -o bare
//
// Each line it reads is an address. `new` before it: in a view that is made for it, else in the one from before. `back` goes back.
#import <Cocoa/Cocoa.h>
#import <Network/Network.h>
#import <WebKit/WebKit.h>

// BARE_NAME is what it calls itself to a site behind the engine's own words, BARE_STORE the number under which it keeps things, or `none` for a place that
// is empty at each start. BARE_RULES is a file of rules for what a page may not load, BARE_PROXY a port of this computer that all goes through.
static WKContentRuleList *rules;
static WKWebsiteDataStore *empty;
static WKWebViewConfiguration *how(void) {
    WKWebViewConfiguration *it = [WKWebViewConfiguration new];
    if (getenv("BARE_NAME")) it.applicationNameForUserAgent = @(getenv("BARE_NAME"));
    if (rules) [it.userContentController addContentRuleList:rules];
    if (getenv("BARE_STORE") && !strcmp(getenv("BARE_STORE"), "none")) {
        if (!empty) empty = [WKWebsiteDataStore nonPersistentDataStore];
        if (getenv("BARE_PROXY")) empty.proxyConfigurations = @[nw_proxy_config_create_http_connect(nw_endpoint_create_host("127.0.0.1", getenv("BARE_PROXY")), nil)];
        it.websiteDataStore = empty;
    } else if (getenv("BARE_STORE")) it.websiteDataStore = [WKWebsiteDataStore dataStoreForIdentifier:[[NSUUID alloc] initWithUUIDString:@(getenv("BARE_STORE"))]];
    return it;
}

// A link that wants a window of its own gets one, in front of the others, as a tab.
@interface Opens : NSObject <WKUIDelegate>
@end
@implementation Opens
- (WKWebView *)webView:(WKWebView *)from createWebViewWithConfiguration:(WKWebViewConfiguration *)its forNavigationAction:(WKNavigationAction *)to windowFeatures:(WKWindowFeatures *)features {
    WKWebView *page = [[WKWebView alloc] initWithFrame:from.superview.bounds configuration:its];
    page.UIDelegate = self;
    [from.superview addSubview:page];
    return page;
}
@end

int main(void) {
    Opens *opens = [Opens new];
    NSApplication *app = NSApplication.sharedApplication;
    app.activationPolicy = NSApplicationActivationPolicyAccessory;
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 1280, 800) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    [w makeKeyAndOrderFront:nil];
    __block WKWebView *page = nil;
    [NSThread detachNewThreadWithBlock:^{
        char line[2048];
        while (fgets(line, sizeof line, stdin)) {
            NSArray<NSString *> *words = [[@(line) stringByTrimmingCharactersInSet:NSCharacterSet.newlineCharacterSet] componentsSeparatedByString:@" "];
            dispatch_async(dispatch_get_main_queue(), ^{
                if ([words[0] isEqual:@"back"]) return (void)[page goBack];
                if (words.count > 1 || !page) {
                    [page removeFromSuperview];
                    page = [[WKWebView alloc] initWithFrame:w.contentView.bounds configuration:how()];
                    page.UIDelegate = opens;
                    for (NSView *old in w.contentView.subviews.copy) [old removeFromSuperview];
                    [w.contentView addSubview:page];
                }
                [page loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:words.lastObject]]];
            });
        }
        exit(0);
    }];
    if (getenv("BARE_RULES")) {
        NSString *said = [NSString stringWithContentsOfFile:@(getenv("BARE_RULES")) encoding:NSUTF8StringEncoding error:nil];
        CFAbsoluteTime from = CFAbsoluteTimeGetCurrent();
        [WKContentRuleListStore.defaultStore compileContentRuleListForIdentifier:@"walk" encodedContentRuleList:said completionHandler:^(WKContentRuleList *it, NSError *why) {
            rules = it;
            fprintf(stderr, "RULES %s %.0f\n", it ? "ready" : why.description.UTF8String, (CFAbsoluteTimeGetCurrent() - from) * 1000);
        }];
    }
    [app run];
}
