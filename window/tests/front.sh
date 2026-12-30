#!/bin/bash
# Whether a window that nobody sees keeps its hands off the keyboard: a small program begins as Nova does, first without
# unseen.m's own way (it has to take the front, or this proves nothing), then with it. For a machine where nobody sits
# (private/tools/free.py <commit> mac26:run:window/tests/front.sh), never for a person's Mac.
set -e
[ -n "$GITHUB_ACTIONS" ] || { echo "only where nobody sits"; exit 2; }
cd "$(dirname "$0")"
at=$(mktemp -d)
cat > "$at/small.m" <<'END'
#import <Cocoa/Cocoa.h>
int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        __block BOOL took = NO;
        [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidBecomeActiveNotification object:nil queue:nil usingBlock:^(NSNotification *n) { took = YES; }];
        NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 300, 200) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        [w makeKeyAndOrderFront:nil];
        [app activateIgnoringOtherApps:YES];
        dispatch_after(dispatch_time(0, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            pid_t front = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
            printf("%s\n", took || front == getpid() ? "FRONT" : "BACK");
            exit(0);
        });
        [app run];
    }
}
END
clang -fobjc-arc -framework Cocoa "$at/small.m" -o "$at/small"
clang -dynamiclib -fobjc-arc -framework Cocoa -framework QuartzCore -framework Carbon -framework Metal \
  -F/System/Library/PrivateFrameworks -framework SkyLight unseen.m -o "$at/unseen.dylib"
bad=0
for n in 1 2 3 4 5; do
  open -a TextEdit; sleep 2
  plain=$("$at/small" 2> /dev/null)
  open -a TextEdit; sleep 2
  mkfifo "$at/pipe$n"
  unseen=$(NOVA_UNSEEN_PIPE="$at/pipe$n" DYLD_INSERT_LIBRARIES="$at/unseen.dylib" "$at/small" 2> "$at/log$n")
  echo "$n: plain $plain, unseen $unseen, $(grep -c 'KEPT FROM' "$at/log$n") asks kept, $(grep -c 'TOOK THE' "$at/log$n") took: $(grep -h 'KEPT FROM' "$at/log$n" | awk '{print $NF}' | tr '\n' ' ')"
  [ "$plain" = FRONT ] && [ "$unseen" = BACK ] && grep -q "KEPT FROM" "$at/log$n" && ! grep -q "TOOK THE" "$at/log$n" || bad=1
done
[ $bad = 0 ] && echo "all so" || { cat "$at"/log*; exit 1; }
