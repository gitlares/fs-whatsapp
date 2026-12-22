// A real click on the emoji grid must reach Rust. NSTableView tracks a press its
// cells pass on and swallows the release, so this sends events through NSApp.
#include "../src/macos/emoji_panel.m"

static int picks;
static double place;
static NSString *picked;

static void heard(int kind, const uint8_t *text, size_t len, double a) {
    if (kind != 1) return;
    picks++;
    place = a;
    picked = [[NSString alloc] initWithBytes:text length:len encoding:NSUTF8StringEncoding];
}

static FSStr fs(const char *s) {
    FSStr out = {0};
    out.ptr = (const void *)s;
    out.len = strlen(s);
    return out;
}

static void drag(NSWindow *window, NSPoint from, NSPoint to) {
    NSEventType types[] = {NSEventTypeLeftMouseDown, NSEventTypeLeftMouseUp};
    for (int i = 0; i < 2; i++) {
        [NSApp postEvent:[NSEvent mouseEventWithType:types[i] location:i ? to : from modifierFlags:0
                                          timestamp:NSProcessInfo.processInfo.systemUptime
                                       windowNumber:window.windowNumber context:nil
                                        eventNumber:i clickCount:1 pressure:i ? 0 : 1]
                 atStart:NO];
    }
    NSEvent *event;
    while ((event = [NSApp nextEventMatchingMask:NSEventMaskAny
                                       untilDate:[NSDate dateWithTimeIntervalSinceNow:0.1]
                                          inMode:NSDefaultRunLoopMode dequeue:YES]))
        [NSApp sendEvent:event];
}

static void expect(BOOL ok, const char *what) {
    if (ok) return;
    fprintf(stderr, "emoji panel: %s (picks: %d)\n", what, picks);
    exit(1);
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSApp.activationPolicy = NSApplicationActivationPolicyAccessory;
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 500, 500)
                                                       styleMask:NSWindowStyleMaskBorderless
                                                         backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        [window orderFront:nil];
        FSEmojiRow rows[] = {{1, fs("Smileys"), 0}, {0, fs("😀\x1f😃\x1f😄"), 0}, {0, fs("🦀\x1f🐙"), 3}};
        FSEmojiFrame frame = {0};
        frame.x = frame.y = 20;
        frame.w = frame.h = 420;
        frame.ppp = window.backingScaleFactor;
        frame.columns = 10;
        frame.rows = rows;
        frame.row_count = 3;
        FSEmojiState state;
        NSView *host = window.contentView;
        expect(fs_emoji_panel((__bridge void *)host, &frame, &state, heard), "the panel did not open");
        [host layoutSubtreeIfNeeded];
        [host displayIfNeeded];

        FSEmojiController *c = objc_getAssociatedObject(host, &panelKey);
        FSEmojiRowView *row = [c.table viewAtColumn:0 row:2 makeIfNecessary:YES];
        CGFloat cell = [row cell];
        NSPoint octopus = [row convertPoint:NSMakePoint(cell * 1.5, 20) toView:nil];
        NSPoint crab = [row convertPoint:NSMakePoint(cell * 0.5, 20) toView:nil];
        drag(window, octopus, octopus);
        expect(picks == 1 && [picked isEqualToString:@"🐙"] && place == 4, "a click did not pick its emoji once");
        drag(window, octopus, crab);
        expect(picks == 1, "releasing on another emoji picked it");
        FSEmojiRowView *heading = [c.table viewAtColumn:0 row:0 makeIfNecessary:YES];
        NSPoint title = [heading convertPoint:NSMakePoint(10, 20) toView:nil];
        drag(window, title, title);
        expect(picks == 1, "a heading picked an emoji");
        fs_emoji_panel_remove((__bridge void *)host);
        [window close];
        puts("Emoji panel clicks passed");
    }
    return 0;
}
