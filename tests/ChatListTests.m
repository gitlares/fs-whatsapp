// One chat changing place glides its neighbours; another list only appears.
#include "../src/macos/chat_list.m"

static void heard(int kind, const uint8_t *text, size_t len, double a, double b) {}

static void expect(BOOL ok, const char *what) {
    if (ok) return;
    fprintf(stderr, "chat list: %s\n", what);
    exit(1);
}

static NSView *host;
static void show(const char *ids) {
    size_t count = strlen(ids);
    FSRow rows[32] = {0};
    for (size_t i = 0; i < count; i++) {
        FSStr id = {(const uint8_t *)ids + i, 1};
        rows[i].id = rows[i].title = id;
    }
    FSListFrame f = {0};
    f.w = 300;
    f.h = 420;
    f.ppp = host.window.backingScaleFactor;
    f.rows = rows;
    f.row_count = f.total = count;
    expect(fs_chat_list((__bridge void *)host, &f, NULL, heard), "the list is drawn");
    // Let AppKit make the rows and their layers, as between two updates.
    [host.window displayIfNeeded];
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.03]];
}

static CALayer *layerOf(NSInteger row) {
    FSListController *c = controllerFor(host, NO, NULL);
    return ((NSView *)[c.table viewAtColumn:0 row:row makeIfNecessary:YES]).superview.layer;
}
static CAAnimationGroup *glide(NSInteger row) { return (id)[layerOf(row) animationForKey:kGlide]; }
static CGFloat from(NSInteger row) { return [[(CABasicAnimation *)glide(row).animations[0] fromValue] doubleValue]; }
static void settle(void) {
    for (NSInteger row = 0; row < 4; row++) [layerOf(row) removeAllAnimations];
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSApp.activationPolicy = NSApplicationActivationPolicyAccessory;
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 300, 420)
                                                       styleMask:NSWindowStyleMaskBorderless
                                                         backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        host = window.contentView;
        host.wantsLayer = YES;
        [window orderFront:nil];
        show("abcd");
        expect(!glide(0) && !glide(3), "the first list only appears");
        show("abcd");
        expect(!glide(0), "an unchanged list stays still");
        if (NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion) {
            show("cabd");
            expect(!glide(0) && !glide(1), "reduced motion keeps the rows still");
            return 0;
        }
        show("cabd");
        expect(glide(0).animations.count == 2, "the chat that moved fades into its place");
        expect(glide(1).animations.count == 1 && from(1) == -kRowHeight && from(2) == -kRowHeight,
               "the chats it passed come down one row");
        expect(!glide(3), "a chat below stays still");
        // The offset must put a row where it was drawn before, not its mirror.
        CALayer *moved = layerOf(1), *top = layerOf(0), *root = host.layer;
        CGFloat want = CGRectGetMidY([root convertRect:top.bounds fromLayer:top]);
        [moved removeAllAnimations];
        moved.transform = CATransform3DMakeTranslation(0, -kRowHeight, 0);
        expect(fabs(CGRectGetMidY([root convertRect:moved.bounds fromLayer:moved]) - want) < 1, "a row glides the right way");
        moved.transform = CATransform3DIdentity;
        settle();
        show("xcabd");
        expect(glide(0).animations.count == 2 && from(1) == -kRowHeight, "a new chat pushes the others down");
        settle();
        show("wzyxq");
        expect(!glide(0) && !glide(1) && !glide(3), "another filter only appears");
        show("qxyzw");
        expect(!glide(0) && !glide(1), "a list in another order only appears");
        [window orderOut:nil];
    }
    return 0;
}
