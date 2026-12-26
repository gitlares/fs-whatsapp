// Real clicks in the sheet's list of chats, while the list changes under it.
#include "../src/macos/sheet.m"

static NSMutableArray<NSDictionary *> *sent;
static NSWindow *owner;
static int failures;

static void heard(const uint8_t *json, size_t len) {
    [sent addObject:[NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:json length:len] options:0 error:nil]];
}

static void check(BOOL ok, NSString *what) {
    if (ok) return;
    failures++;
    fprintf(stderr, "FAILED: %s\n", what.UTF8String);
}

static NSArray<NSString *> *people(NSUInteger count) {
    NSMutableArray *all = [NSMutableArray new];
    for (NSUInteger i = 0; i < count; i++) [all addObject:[NSString stringWithFormat:@"Person %02lu", (unsigned long)i]];
    return all;
}

static void show(NSArray<NSString *> *order, NSArray<NSString *> *picked, NSString *note) {
    NSMutableArray *rows = [NSMutableArray new], *chosen = [NSMutableArray new];
    for (NSString *name in order)
        [rows addObject:@{@"id": name, @"title": name, @"subtitle": @"", @"avatar": @"", @"seed": name,
                          @"checked": @([picked containsObject:name]), @"enabled": @YES}];
    for (NSString *name in picked) [chosen addObject:@{@"id": name, @"title": name, @"remove": [@"Remove " stringByAppendingString:name]}];
    NSDictionary *spec = @{@"key": @"forward", @"title": @"Forward message", @"paragraphs": @[], @"fields": @[], @"checks": @[],
        @"note": note,
        @"picker": @{@"clear_on_pick": @NO, @"placeholder": @"Search chats", @"search": @"", @"rows": rows,
                     @"empty": @"No chats", @"chosen": @{@"hint": @"Nobody yet", @"items": chosen}},
        @"buttons": @[@{@"title": picked.count > 1 ? @"Review" : @"Forward", @"role": @"primary", @"enabled": @(picked.count > 0)},
                      @{@"title": @"Cancel", @"role": @"cancel", @"enabled": @YES}]};
    NSData *data = [NSJSONSerialization dataWithJSONObject:spec options:0 error:nil];
    fs_sheet((__bridge void *)owner.contentView, data.bytes, data.length, heard);
    [sheet.alert.window displayIfNeeded];
}

static void settle(void) { [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]]; }

static NSEvent *mouse(NSEventType type, NSPoint at) {
    return [NSEvent mouseEventWithType:type location:at modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
        windowNumber:sheet.alert.window.windowNumber context:nil eventNumber:0 clickCount:1 pressure:type == NSEventTypeLeftMouseDown ? 1 : 0];
}

static NSPoint place(NSView *view) {
    return [view convertPoint:NSMakePoint(NSMidX(view.bounds), NSMidY(view.bounds)) toView:nil];
}

static NSView *rowOf(NSString *name) {
    for (NSUInteger i = 0; i < sheet.rows.count; i++)
        if ([sheet.rows[i][@"id"] isEqual:name]) return [sheet.table viewAtColumn:0 row:i makeIfNecessary:YES];
    return nil;
}

// The test app is never active, and an inactive window keeps the first click.
@implementation FSSTable (Test)
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
@end

// `during` runs while the button is down.
static NSArray<NSString *> *clickView(NSView *view, void (^during)(void)) {
    [sent removeAllObjects];
    NSPoint at = place(view);
    NSTimer *up = [NSTimer timerWithTimeInterval:0.05 repeats:NO block:^(NSTimer *t) {
        if (during) during();
        [NSApp postEvent:mouse(NSEventTypeLeftMouseUp, at) atStart:NO];
    }];
    [NSRunLoop.currentRunLoop addTimer:up forMode:NSRunLoopCommonModes];
    [NSRunLoop.currentRunLoop addTimer:up forMode:NSEventTrackingRunLoopMode];
    [NSApp postEvent:mouse(NSEventTypeLeftMouseDown, at) atStart:NO];
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:0.4];
    NSEvent *event;
    while ((event = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:end inMode:NSDefaultRunLoopMode dequeue:YES]))
        [NSApp sendEvent:event];
    NSMutableArray *rows = [NSMutableArray new];
    for (NSDictionary *e in sent) if ([e[@"kind"] isEqual:@"toggle"]) [rows addObject:e[@"row"]];
    return rows;
}

static NSString *highlighted(void) {
    NSInteger row = sheet.table.selectedRow;
    return row < 0 ? @"" : sheet.rows[row][@"id"];
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSApp.activationPolicy = NSApplicationActivationPolicyAccessory;
        sent = [NSMutableArray new];
        owner = [[NSWindow alloc] initWithContentRect:NSMakeRect(80, 80, 1000, 760)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        owner.releasedWhenClosed = NO;
        [owner orderFront:nil];
        NSArray *all = people(30);
        show(all, @[], @"0 selected");
        // Let the sheet finish coming down.
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.7]];

        // A plain click takes the person under the pointer, scrolled too.
        [sheet.table scrollRowToVisible:14];
        settle();
        NSArray *got = clickView(rowOf(@"Person 12"), nil);
        check([got isEqual:@[@"Person 12"]], [NSString stringWithFormat:@"a click takes its person: %@", got]);

        // Choosing leaves every row, and the sheet, where they were.
        NSPoint before = place(rowOf(@"Person 12"));
        NSRect frame = sheet.alert.window.frame;
        show(all, @[@"Person 12"], @"1 selected");
        show(all, @[@"Person 12", @"Person 13"], @"2 selected\nYou can forward to up to 5 chats");
        settle();
        check(NSEqualPoints(before, place(rowOf(@"Person 12"))), [NSString stringWithFormat:@"rows stay put: %@ then %@",
            NSStringFromPoint(before), NSStringFromPoint(place(rowOf(@"Person 12")))]);
        check(NSEqualRects(frame, sheet.alert.window.frame), [NSString stringWithFormat:@"the sheet keeps its size: %@ then %@",
            NSStringFromRect(frame), NSStringFromRect(sheet.alert.window.frame)]);

        // The highlight belongs to a person, not to a place in the list.
        NSMutableArray *moved = [all mutableCopy];
        [moved removeObject:@"Person 29"];
        [moved insertObject:@"Person 29" atIndex:0];
        show(moved, @[@"Person 12"], @"1 selected");
        settle();
        check([highlighted() isEqual:@"Person 12"], [@"the highlight follows its person: " stringByAppendingString:highlighted()]);

        // A list that changes while the button is down still takes the person pressed.
        show(all, @[], @"0 selected");
        settle();
        got = clickView(rowOf(@"Person 13"), ^{ show(moved, @[], @"0 selected"); });
        check([got isEqual:@[@"Person 13"]], [NSString stringWithFormat:@"a press keeps its person: %@", got]);

        // An empty search does not shrink or stretch the sheet.
        show(@[], @[], @"0 selected");
        settle();
        check(NSEqualRects(frame, sheet.alert.window.frame), @"no matches keep the size");
#ifndef BEFORE
        // Everyone chosen is in view under the list, and a click takes them out.
        show(all, @[@"Person 01", @"Person 02", @"Person 03", @"Person 04", @"Person 05"], @"5 selected");
        settle();
        check(sheet.chips.subviews.count == 5, @"each choice has its chip");
        for (NSView *chip in sheet.chips.subviews)
            check(NSContainsRect(sheet.chips.visibleRect, chip.frame), @"five chips fit without scrolling");
        NSButton *chip = sheet.chips.subviews[3];
        NSView *hit = [sheet.alert.window.contentView.superview hitTest:place(chip)];
        check(hit == chip, @"the pointer reaches a chip");
        [sent removeAllObjects];
        [chip performClick:nil];
        check(sent.count == 1 && [sent[0][@"kind"] isEqual:@"toggle"] && [sent[0][@"row"] isEqual:@"Person 04"],
              @"a chip removes its person");
#endif
        fs_sheet_hide();
        if (!failures) puts("sheet tests passed");
        return failures ? 1 : 0;
    }
}
