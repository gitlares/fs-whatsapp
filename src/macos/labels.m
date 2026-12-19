#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// The chip rows of the chat list (the built-in filters, slot 1, and the label
// chips under them, slot 0, which also has the manage button), the labels
// submenu of a chat's context menu, and the system colour panel the label
// manager uses. Both rows are the one view type below, one instance each. The
// chips are one transparent view drawn with CoreGraphics, as the rail's
// plates are: Rust lays the row out and scrolls it, and describes each chip as
// plain data; this file draws them, answers the pointer, the cursor and
// VoiceOver, and reports a click as the label's id. The C mirror of these
// structs lives in labels.rs: keep both in step.

typedef struct {
    const uint8_t *ptr;
    size_t len;
} FSLStr;

typedef struct {
    // 0 a label's chip, 1 the manage button.
    uint8_t kind, selected, focus, has_dot;
    // x, y, w, h in egui points, in the window.
    double rect[4];
    uint8_t dot[4];
    FSLStr id, name, count, tooltip, access, icon;
} FSLItem;

typedef struct {
    uint8_t text[4], secondary[4], accent[4];
    uint8_t selected_fill[4], hover_fill[4], edge[4];
} FSLStyle;

typedef struct {
    double x, y, w, h, ppp;
    uint8_t hidden;
    uint64_t signature;
    // The width of the fade over the right edge, 0 for none.
    double fade, fade_left;
    const FSLItem *items;
    size_t count;
    FSLStyle style;
} FSLFrame;

typedef struct {
    FSLStr id, name;
    uint8_t rgba[4];
    uint8_t worn;
} FSLMenuLabel;

// kind: 1 label chip clicked (a: label id), 8 filter chip clicked (a: filter id),
// 2 manage button, 3 menu toggled a label
// (a: chat, b: label), 4 menu asked for a new label, 5 menu asked for the
// manager, 6 colour chosen (a: target, b: "rrggbb"), 7 colour panel closed (a: target).
typedef void (*FSLEvent)(int kind, const uint8_t *a, size_t alen, const uint8_t *b, size_t blen);

static const CGFloat kGap = 5;

static NSColor *lcol(const uint8_t *c) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:c[3] / 255.0];
}

static NSString *lstr(FSLStr s) {
    if (!s.ptr || !s.len) return @"";
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}

static void lemit(FSLEvent notify, int kind, NSString *a, NSString *b) {
    if (!notify) return;
    const char *pa = a.UTF8String ?: "", *pb = b.UTF8String ?: "";
    notify(kind, (const uint8_t *)pa, strlen(pa), (const uint8_t *)pb, strlen(pb));
}

@interface FSLabelData : NSObject {
@public
    uint8_t dot[4];
}
@property(nonatomic) uint8_t kind;
@property(nonatomic) BOOL selected, focus, hasDot;
@property(nonatomic) CGRect rect;
@property(nonatomic, copy) NSString *lid, *name, *count, *tooltip, *access;
@property(nonatomic, strong) NSData *icon;
@end
@implementation FSLabelData
@end

@class FSLabelsView;

@interface FSLabelButton : NSAccessibilityElement
@property(nonatomic, weak) FSLabelsView *owner;
@property(nonatomic) NSInteger index;
@end

@interface FSLabelsView : NSView
@property(nonatomic) FSLEvent notify;
@property(nonatomic, copy) NSArray<FSLabelData *> *items;
@property(nonatomic) FSLStyle style;
@property(nonatomic) CGFloat scale, backing, fade, fadeLeft;
@property(nonatomic) CGPoint origin;
@property(nonatomic) uint64_t signature;
@property(nonatomic) NSInteger hovered, pressed, slot;
@property(nonatomic) NSMutableDictionary<NSString *, id> *masks;
@property(nonatomic) NSArray<FSLabelButton *> *buttons;
- (CGRect)rectAt:(NSInteger)index;
- (NSInteger)indexAt:(NSPoint)point;
- (void)emit:(NSInteger)index;
- (NSRect)screenRectAt:(NSInteger)index;
@end

@implementation FSLabelButton
- (BOOL)isAccessibilityElement { return YES; }
- (NSAccessibilityRole)accessibilityRole { return NSAccessibilityButtonRole; }
- (id)accessibilityParent { return self.owner; }
- (NSString *)accessibilityLabel {
    return self.index < (NSInteger)self.owner.items.count ? self.owner.items[self.index].access : @"";
}
- (NSRect)accessibilityFrame { return [self.owner screenRectAt:self.index]; }
- (BOOL)isAccessibilitySelected {
    return self.index < (NSInteger)self.owner.items.count && self.owner.items[self.index].selected;
}
- (BOOL)accessibilityPerformPress {
    [self.owner emit:self.index];
    return YES;
}
@end

@implementation FSLabelsView
- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return NO; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }

// An item's rectangle in the view's own points.
- (CGRect)rectAt:(NSInteger)index {
    CGRect r = self.items[index].rect;
    return CGRectMake((r.origin.x - self.origin.x) * self.scale, (r.origin.y - self.origin.y) * self.scale,
                      r.size.width * self.scale, r.size.height * self.scale);
}

- (NSInteger)indexAt:(NSPoint)point {
    if (!NSPointInRect(point, self.bounds)) return -1;
    for (NSInteger i = 0; i < (NSInteger)self.items.count; i++)
        if (CGRectContainsPoint([self rectAt:i], point)) return i;
    return -1;
}

// Only the chips take the pointer; the wheel and the gaps between them stay
// with egui, which scrolls the row.
- (NSView *)hitTest:(NSPoint)point {
    if (self.hidden) return nil;
    NSPoint local = [self convertPoint:point fromView:self.superview];
    return [self indexAt:local] >= 0 ? self : nil;
}

- (void)emit:(NSInteger)index {
    if (index < 0 || index >= (NSInteger)self.items.count || !self.notify) return;
    FSLabelData *d = self.items[index];
    lemit(self.notify, d.kind == 1 ? 2 : (self.slot == 1 ? 8 : 1), d.lid, nil);
}

- (NSRect)screenRectAt:(NSInteger)index {
    if (index < 0 || index >= (NSInteger)self.items.count || !self.window) return NSZeroRect;
    CGRect visible = CGRectIntersection([self rectAt:index], self.bounds);
    return [self.window convertRectToScreen:[self convertRect:visible toView:nil]];
}

- (NSArray *)accessibilityChildren {
    if (!self.buttons) {
        NSMutableArray *buttons = [NSMutableArray new];
        for (NSInteger i = 0; i < (NSInteger)self.items.count; i++) {
            FSLabelButton *b = [FSLabelButton new];
            b.owner = self;
            b.index = i;
            [buttons addObject:b];
        }
        self.buttons = buttons;
    }
    return self.buttons;
}
- (BOOL)isAccessibilityElement { return NO; }

- (void)resetCursorRects {
    for (NSInteger i = 0; i < (NSInteger)self.items.count; i++) {
        CGRect visible = CGRectIntersection([self rectAt:i], self.bounds);
        if (!CGRectIsEmpty(visible)) [self addCursorRect:visible cursor:NSCursor.pointingHandCursor];
    }
}

- (NSString *)view:(NSView *)view stringForToolTip:(NSToolTipTag)tag point:(NSPoint)point userData:(void *)data {
    NSInteger index = (NSInteger)(intptr_t)data;
    return index < (NSInteger)self.items.count ? self.items[index].tooltip : @"";
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *old in self.trackingAreas) [self removeTrackingArea:old];
    [self addTrackingArea:[[NSTrackingArea alloc]
        initWithRect:NSZeroRect
             options:NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveInActiveApp |
                     NSTrackingInVisibleRect
               owner:self userInfo:nil]];
    [self trackPointer];
}

- (void)trackPointer {
    NSInteger now = -1;
    if (self.window && !self.hidden) {
        NSPoint p = [self convertPoint:self.window.mouseLocationOutsideOfEventStream fromView:nil];
        now = [self indexAt:p];
    }
    if (now != self.hovered) { self.hovered = now; [self setNeedsDisplay:YES]; }
}
- (void)mouseEntered:(NSEvent *)event { [self trackPointer]; }
- (void)mouseMoved:(NSEvent *)event { [self trackPointer]; }
- (void)mouseExited:(NSEvent *)event {
    self.hovered = -1;
    self.pressed = -1;
    [self setNeedsDisplay:YES];
}

- (void)mouseDown:(NSEvent *)event {
    self.pressed = [self indexAt:[self convertPoint:event.locationInWindow fromView:nil]];
    [self setNeedsDisplay:YES];
}
- (void)mouseDragged:(NSEvent *)event { [self setNeedsDisplay:YES]; }
- (void)mouseUp:(NSEvent *)event {
    NSInteger pressed = self.pressed;
    self.pressed = -1;
    [self setNeedsDisplay:YES];
    if (pressed >= 0 && [self indexAt:[self convertPoint:event.locationInWindow fromView:nil]] == pressed)
        [self emit:pressed];
}

// The manage button's glyph, as a mask of its size in pixels.
- (CGImageRef)maskForData:(NSData *)data pixels:(CGFloat)pixels {
    NSString *key = [NSString stringWithFormat:@"%lu@%d", (unsigned long)data.hash, (int)pixels];
    id hit = self.masks[key];
    if (hit) return hit == NSNull.null ? NULL : (__bridge CGImageRef)hit;
    CGImageRef mask = NULL;
    NSImage *image = [[NSImage alloc] initWithData:data];
    if (image.isValid) {
        NSRect rect = NSMakeRect(0, 0, pixels, pixels);
        mask = [image CGImageForProposedRect:&rect context:nil hints:nil];
    }
    self.masks[key] = mask ? (__bridge id)mask : NSNull.null;
    return mask;
}

static void lfillPill(CGContextRef cg, CGRect rect, CGFloat radius, NSColor *color) {
    CGPathRef path = CGPathCreateWithRoundedRect(rect, radius, radius, NULL);
    CGContextSetFillColorWithColor(cg, color.CGColor);
    CGContextAddPath(cg, path);
    CGContextFillPath(cg);
    CGPathRelease(path);
}

- (void)drawRect:(NSRect)dirty {
    CGContextRef cg = NSGraphicsContext.currentContext.CGContext;
    FSLStyle st = self.style;
    CGFloat s = self.scale;
    CGContextSaveGState(cg);
    CGContextClipToRect(cg, self.bounds);
    CGContextScaleCTM(cg, s, s);
    CGFloat unit = s * self.backing;
    BOOL fading = self.fade > 0 || self.fadeLeft > 0;
    if (fading) CGContextBeginTransparencyLayer(cg, NULL);
    NSFont *nameFont = [NSFont systemFontOfSize:12.5 weight:NSFontWeightMedium];
    NSFont *countFont = [NSFont systemFontOfSize:11.5 weight:NSFontWeightRegular];
    for (NSInteger i = 0; i < (NSInteger)self.items.count; i++) {
        FSLabelData *d = self.items[i];
        CGRect rect = CGRectMake(d.rect.origin.x - self.origin.x, d.rect.origin.y - self.origin.y,
                                 d.rect.size.width, d.rect.size.height);
        BOOL hot = i == self.hovered || d.focus;
        if (d.kind == 1) {
            // The plus: only its glyph changes with the pointer.
            CGFloat side = 15;
            CGRect icon = CGRectMake(CGRectGetMidX(rect) - side / 2, CGRectGetMidY(rect) - side / 2, side, side);
            CGImageRef mask = d.icon.length ? [self maskForData:d.icon pixels:ceil(side * unit)] : NULL;
            if (mask) {
                CGContextSaveGState(cg);
                CGContextTranslateCTM(cg, icon.origin.x, icon.origin.y + side);
                CGContextScaleCTM(cg, 1, -1);
                CGContextClipToMask(cg, CGRectMake(0, 0, side, side), mask);
                CGContextSetFillColorWithColor(cg, lcol(hot ? st.text : st.secondary).CGColor);
                CGContextFillRect(cg, CGRectMake(0, 0, side, side));
                CGContextRestoreGState(cg);
            }
            continue;
        }
        CGFloat radius = rect.size.height / 2;
        NSColor *ink = lcol(d.selected ? st.accent : st.secondary);
        if (d.selected) {
            lfillPill(cg, rect, radius, lcol(st.selected_fill));
        } else {
            if (hot) lfillPill(cg, rect, radius, lcol(st.hover_fill));
            CGPathRef edge = CGPathCreateWithRoundedRect(CGRectInset(rect, 0.5, 0.5), radius - 0.5, radius - 0.5, NULL);
            CGContextSetStrokeColorWithColor(cg, lcol(st.edge).CGColor);
            CGContextSetLineWidth(cg, 1);
            CGContextAddPath(cg, edge);
            CGContextStrokePath(cg);
            CGPathRelease(edge);
        }
        CGFloat x = rect.origin.x + 9;
        if (d.hasDot) {
            CGContextSetFillColorWithColor(cg, lcol(d->dot).CGColor);
            CGContextFillEllipseInRect(cg, CGRectMake(rect.origin.x + 13 - 4, CGRectGetMidY(rect) - 4, 8, 8));
            x += 8 + kGap;
        }
        NSDictionary *nameAttrs = @{NSFontAttributeName: nameFont, NSForegroundColorAttributeName: ink};
        NSSize name = [d.name sizeWithAttributes:nameAttrs];
        [d.name drawAtPoint:NSMakePoint(x, CGRectGetMidY(rect) - name.height / 2) withAttributes:nameAttrs];
        if (d.count.length) {
            NSDictionary *countAttrs = @{NSFontAttributeName: countFont, NSForegroundColorAttributeName: ink};
            NSSize count = [d.count sizeWithAttributes:countAttrs];
            [d.count drawAtPoint:NSMakePoint(x + name.width + kGap, CGRectGetMidY(rect) - count.height / 2)
                  withAttributes:countAttrs];
        }
    }
    if (fading) {
        // The chips cut off at the edge fade out into whatever is behind the
        // row, the window's own material included.
        CGFloat width = NSWidth(self.bounds) / s, height = NSHeight(self.bounds) / s;
        CGColorSpaceRef space = CGColorSpaceCreateDeviceGray();
        CGFloat comps[] = {1, 0, 1, 1};
        CGGradientRef gradient = CGGradientCreateWithColorComponents(space, comps, NULL, 2);
        CGContextSetBlendMode(cg, kCGBlendModeDestinationOut);
        if (self.fade > 0) {
            CGContextSaveGState(cg);
            CGFloat from = width - self.fade;
            CGContextClipToRect(cg, CGRectMake(from, 0, self.fade, height));
            CGContextDrawLinearGradient(cg, gradient, CGPointMake(from, 0), CGPointMake(width, 0), 0);
            CGContextRestoreGState(cg);
        }
        if (self.fadeLeft > 0) {
            CGContextSaveGState(cg);
            CGContextClipToRect(cg, CGRectMake(0, 0, self.fadeLeft, height));
            CGContextDrawLinearGradient(cg, gradient, CGPointMake(self.fadeLeft, 0), CGPointMake(0, 0), 0);
            CGContextRestoreGState(cg);
        }
        CGGradientRelease(gradient);
        CGColorSpaceRelease(space);
        CGContextEndTransparencyLayer(cg);
    }
    CGContextRestoreGState(cg);
}
@end

// One key per row: 0 the label chips, 1 the built-in filters.
static char labelsKeys[2];

static FSLabelsView *labelsFor(NSView *host, int slot, BOOL create) {
    FSLabelsView *view = objc_getAssociatedObject(host, &labelsKeys[slot]);
    if (view || !create) return view;
    view = [[FSLabelsView alloc] initWithFrame:NSZeroRect];
    view.slot = slot;
    view.hovered = view.pressed = -1;
    // Since macOS 14 a view's drawing may reach past its bounds unless it clips.
    view.clipsToBounds = YES;
    view.scale = 1;
    view.backing = 1;
    view.masks = [NSMutableDictionary new];
    view.items = @[];
    [host addSubview:view];
    objc_setAssociatedObject(host, &labelsKeys[slot], view, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return view;
}

// Hides the chips (the frame is NULL), or lays them out and updates what changed.
bool fs_labels(void *hostView, int slot, const FSLFrame *f, FSLEvent notify) {
    NSView *host = (__bridge NSView *)hostView;
    NSWindow *window = host.window;
    FSLabelsView *view = labelsFor(host, slot, f && window);
    if (!view) return false;
    view.notify = notify;
    if (!f || !window) {
        view.hidden = YES;
        return true;
    }
    CGFloat backing = window.backingScaleFactor, scale = f->ppp / backing;
    BOOL rescaled = fabs(scale - view.scale) > 1e-6 || fabs(backing - view.backing) > 1e-6;
    if (rescaled) [view.masks removeAllObjects];
    view.scale = scale;
    view.backing = backing;
    view.style = f->style;
    NSRect rect = NSMakeRect(f->x * scale, f->y * scale, f->w * scale, f->h * scale);
    if (!host.isFlipped) rect.origin.y = NSHeight(host.bounds) - NSMaxY(rect);
    BOOL moved = !NSEqualRects(view.frame, rect) || view.origin.x != f->x || view.origin.y != f->y;
    view.origin = CGPointMake(f->x, f->y);
    if (!NSEqualRects(view.frame, rect)) view.frame = rect;
    BOOL changed = rescaled || moved || view.signature != f->signature || view.fade != f->fade ||
                   view.fadeLeft != f->fade_left;
    if (changed) {
        NSMutableArray *items = [NSMutableArray arrayWithCapacity:f->count];
        for (size_t i = 0; i < f->count; i++) {
            const FSLItem *it = &f->items[i];
            FSLabelData *d = [FSLabelData new];
            d.kind = it->kind;
            d.selected = it->selected;
            d.focus = it->focus;
            d.hasDot = it->has_dot;
            d.rect = CGRectMake(it->rect[0], it->rect[1], it->rect[2], it->rect[3]);
            memcpy(d->dot, it->dot, 4);
            d.lid = lstr(it->id);
            d.name = lstr(it->name);
            d.count = lstr(it->count);
            d.tooltip = lstr(it->tooltip);
            d.access = lstr(it->access);
            if (it->icon.ptr && it->icon.len) d.icon = [NSData dataWithBytes:it->icon.ptr length:it->icon.len];
            [items addObject:d];
        }
        view.items = items;
        view.fade = f->fade;
        view.fadeLeft = f->fade_left;
        view.buttons = nil;
        view.signature = f->signature;
        [view removeAllToolTips];
        for (NSInteger i = 0; i < (NSInteger)items.count; i++)
            if (((FSLabelData *)items[i]).tooltip.length) [view addToolTipRect:[view rectAt:i] owner:view userData:(void *)(intptr_t)i];
        [window invalidateCursorRectsForView:view];
        [view setNeedsDisplay:YES];
        NSAccessibilityPostNotification(view, NSAccessibilityLayoutChangedNotification);
    }
    view.hidden = f->hidden;
    [view trackPointer];
    return true;
}

void fs_labels_remove(void *hostView) {
    NSView *host = (__bridge NSView *)hostView;
    for (int slot = 0; slot < 2; slot++) {
        FSLabelsView *view = objc_getAssociatedObject(host, &labelsKeys[slot]);
        if (!view) continue;
        view.notify = NULL;
        [view removeFromSuperview];
        objc_setAssociatedObject(host, &labelsKeys[slot], nil, OBJC_ASSOCIATION_ASSIGN);
    }
}

// The chips as drawn, premultiplied RGBA at the window's pixel scale, for the
// demo's screenshots. Origin in the host's top-left space, in pixels.
bool fs_labels_snapshot(void *hostView, int slot, uint8_t **rgba, int32_t *w, int32_t *h, int32_t *x, int32_t *y) {
    NSView *host = (__bridge NSView *)hostView;
    FSLabelsView *view = objc_getAssociatedObject(host, &labelsKeys[slot]);
    if (!view || view.hidden || !host.window) return false;
    CGFloat backing = host.window.backingScaleFactor;
    NSRect bounds = view.bounds;
    NSBitmapImageRep *rep = [view bitmapImageRepForCachingDisplayInRect:bounds];
    [view cacheDisplayInRect:bounds toBitmapImageRep:rep];
    int width = (int)rep.pixelsWide, height = (int)rep.pixelsHigh;
    size_t bytes = (size_t)width * height * 4;
    uint8_t *out = malloc(bytes);
    CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
    CGContextRef cg = CGBitmapContextCreate(out, width, height, 8, width * 4, space,
                                            kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    CGContextClearRect(cg, CGRectMake(0, 0, width, height));
    CGContextDrawImage(cg, CGRectMake(0, 0, width, height), rep.CGImage);
    CGContextRelease(cg);
    NSRect frame = view.frame;
    CGFloat top = host.isFlipped ? NSMinY(frame) : NSHeight(host.bounds) - NSMaxY(frame);
    *rgba = out;
    *w = width;
    *h = height;
    *x = (int32_t)lrint(NSMinX(frame) * backing);
    *y = (int32_t)lrint(top * backing);
    return true;
}

void fs_labels_free(uint8_t *rgba) { free(rgba); }

// ---------------------------------------------------------------------------
// The labels submenu of a chat's context menu: a native menu at the pointer,
// each label with its colour dot and a check when the chat wears it.

@interface FSLabelMenuTarget : NSObject
@property(nonatomic) FSLEvent notify;
@property(nonatomic, copy) NSString *chat;
@end
@implementation FSLabelMenuTarget
- (void)toggle:(NSMenuItem *)item { lemit(self.notify, 3, self.chat, item.representedObject); }
- (void)create:(NSMenuItem *)item { lemit(self.notify, 4, self.chat, nil); }
- (void)manage:(NSMenuItem *)item { lemit(self.notify, 5, self.chat, nil); }
@end

static NSImage *dotImage(const uint8_t *rgba) {
    NSColor *color = lcol(rgba);
    NSImage *image = [NSImage imageWithSize:NSMakeSize(10, 10) flipped:NO drawingHandler:^BOOL(NSRect rect) {
        [color setFill];
        [[NSBezierPath bezierPathWithOvalInRect:NSInsetRect(rect, 0.5, 0.5)] fill];
        return YES;
    }];
    image.template = NO;
    return image;
}

// Pops the menu once the frame that asked for it has returned: AppKit runs the
// menu's own event loop, which must not run inside egui's frame.
void fs_label_menu(const uint8_t *chat, size_t chatLen, const FSLMenuLabel *labels, size_t count,
                   const uint8_t *newTitle, size_t newLen, const uint8_t *manageTitle, size_t manageLen,
                   FSLEvent notify) {
    FSLabelMenuTarget *target = [FSLabelMenuTarget new];
    target.notify = notify;
    target.chat = lstr((FSLStr){chat, chatLen});
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@""];
    menu.autoenablesItems = NO;
    for (size_t i = 0; i < count; i++) {
        NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:lstr(labels[i].name) action:@selector(toggle:)
                                               keyEquivalent:@""];
        item.target = target;
        item.representedObject = lstr(labels[i].id);
        item.image = dotImage(labels[i].rgba);
        item.state = labels[i].worn ? NSControlStateValueOn : NSControlStateValueOff;
        [menu addItem:item];
    }
    if (count) [menu addItem:NSMenuItem.separatorItem];
    NSMenuItem *create = [[NSMenuItem alloc] initWithTitle:lstr((FSLStr){newTitle, newLen})
                                                    action:@selector(create:) keyEquivalent:@""];
    create.target = target;
    [menu addItem:create];
    NSMenuItem *manage = [[NSMenuItem alloc] initWithTitle:lstr((FSLStr){manageTitle, manageLen})
                                                    action:@selector(manage:) keyEquivalent:@""];
    manage.target = target;
    [menu addItem:manage];
    dispatch_async(dispatch_get_main_queue(), ^{
        // The target is held by the items only weakly: keep it for the menu's life.
        [menu popUpMenuPositioningItem:nil atLocation:NSEvent.mouseLocation inView:nil];
        (void)target;
    });
}

// ---------------------------------------------------------------------------
// The system colour panel, for a label's custom colour.

@interface FSColorTarget : NSObject
@property(nonatomic) FSLEvent notify;
@property(nonatomic, copy) NSString *target;
@property(nonatomic) BOOL setting;
@end
@implementation FSColorTarget
- (void)changed:(NSColorPanel *)panel {
    if (self.setting) return;
    NSColor *c = [panel.color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    if (!c) return;
    NSString *hex = [NSString stringWithFormat:@"%02x%02x%02x", (int)lrint(c.redComponent * 255),
                     (int)lrint(c.greenComponent * 255), (int)lrint(c.blueComponent * 255)];
    lemit(self.notify, 6, self.target, hex);
}
- (void)closed:(NSNotification *)note { lemit(self.notify, 7, self.target, nil); }
@end

static FSColorTarget *colorTarget;

// Shows the shared colour panel on `rgb`, reporting each change under `target`.
void fs_color_panel(const uint8_t *target, size_t targetLen, const uint8_t *rgb, FSLEvent notify) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        colorTarget = [FSColorTarget new];
        [NSNotificationCenter.defaultCenter addObserver:colorTarget selector:@selector(closed:)
                                                   name:NSWindowWillCloseNotification
                                                 object:NSColorPanel.sharedColorPanel];
    });
    NSColorPanel *panel = NSColorPanel.sharedColorPanel;
    colorTarget.notify = notify;
    colorTarget.target = lstr((FSLStr){target, targetLen});
    colorTarget.setting = YES;
    panel.showsAlpha = NO;
    panel.continuous = YES;
    panel.target = colorTarget;
    panel.action = @selector(changed:);
    panel.color = [NSColor colorWithSRGBRed:rgb[0] / 255.0 green:rgb[1] / 255.0 blue:rgb[2] / 255.0 alpha:1];
    colorTarget.setting = NO;
    [panel makeKeyAndOrderFront:nil];
}

// Closes the panel without reporting it, when the manager goes away.
void fs_color_panel_close(void) {
    if (!colorTarget) return;
    FSLEvent notify = colorTarget.notify;
    colorTarget.notify = NULL;
    NSColorPanel *panel = NSColorPanel.sharedColorPanel;
    panel.target = nil;
    panel.action = NULL;
    [panel orderOut:nil];
    colorTarget.notify = notify;
}

// The system waits about a second before a tooltip. The label dots and chips
// name themselves by tooltip, so this app asks for 150 ms: a per-app default,
// registered before any tooltip can be shown, that the user's own setting wins over.
__attribute__((constructor)) static void fsTooltipDelay(void) {
    [NSUserDefaults.standardUserDefaults registerDefaults:@{@"NSInitialToolTipDelay" : @150}];
}
