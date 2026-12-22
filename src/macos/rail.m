#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// The navigation rail's plates, icons and counts, drawn by one transparent
// view with CoreGraphics. No view or layer per button: the pointer, the
// cursor, the tooltips and VoiceOver are answered here from the item list.
// The rail's background stays the window's system material, which the window
// already hosts behind its content, tinted by the palette as before.
// The C mirror of these structs lives in rail.rs: keep both in step.

typedef struct {
    const uint8_t *ptr;
    size_t len;
} FSRStr;

typedef struct {
    uint8_t id, lit, has_badge;
    // x, y, w, h in logical points, in the window.
    double plate[4], badge[4], outer[4];
    uint8_t ring_rest[4], ring_hover[4], ring_lit[4];
    FSRStr badge_text, tooltip, access, icon;
    // Our avatar, drawn as a circle in place of a plate.
    uint8_t avatar, has_dot;
    uint8_t fill[4], ring[4];
    FSRStr picture, initials;
} FSRailItem;

typedef struct {
    uint8_t text[4], secondary[4], accent[4], on_accent[4];
    uint8_t selected_fill[4], hover_fill[4], selected_edge[4], hover_edge[4], shadow[4];
    uint8_t vibrant;
} FSRailStyle;

typedef struct {
    double x, y, w, h, ppp;
    uint8_t disabled;
    uint64_t signature;
    const FSRailItem *items;
    size_t count;
    FSRailStyle style;
} FSRailFrame;

// A click reports the destination's id. 255 is our avatar; 250 and 251 are a
// mouse wheel turned over it, towards the next account and back.
typedef void (*FSRailEvent)(int id);

static const int kWheelNext = 250, kWheelBack = 251;
static const CGFloat kAvatarDot = 4.5, kAvatarDotRing = 6;

static const CGFloat kIcon = 20, kRadius = 10, kPressed = 0.92, kRing = 1.5;

static NSColor *rcol(const uint8_t *c) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:c[3] / 255.0];
}

static NSString *rstr(FSRStr s) {
    if (!s.ptr || !s.len) return @"";
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}

@interface FSRailData : NSObject {
@public
    uint8_t ringRest[4], ringHover[4], ringLit[4], fill[4], ring[4];
}
@property(nonatomic) int rid;
@property(nonatomic) BOOL lit, hasBadge;
@property(nonatomic) CGRect plate, badge, outer;
@property(nonatomic, copy) NSString *badgeText, *tooltip, *access, *picture, *initials;
@property(nonatomic) BOOL avatar, hasDot;
@property(nonatomic, strong) NSData *avatarIcon;
@end
@implementation FSRailData
@end

@class FSRailView;

@interface FSRailButton : NSAccessibilityElement
@property(nonatomic, weak) FSRailView *owner;
@property(nonatomic) NSInteger index;
@end

@interface FSRailView : NSView
@property(nonatomic) BOOL disabled;
@property(nonatomic) FSRailEvent notify;
@property(nonatomic, copy) NSArray<FSRailData *> *items;
@property(nonatomic) FSRailStyle style;
@property(nonatomic) CGFloat scale, backing;
@property(nonatomic) CGPoint origin;
@property(nonatomic) uint64_t signature;
@property(nonatomic) NSInteger hovered, pressed, keyboardIndex;
@property(nonatomic) NSMutableDictionary<NSString *, id> *masks;
@property(nonatomic) NSMutableDictionary<NSNumber *, NSData *> *icons;
@property(nonatomic) NSArray<FSRailButton *> *buttons;
@property(nonatomic) NSImage *picture;
@property(nonatomic, copy) NSString *pictureKey;
- (CGRect)plateAt:(NSInteger)index;
- (NSInteger)indexAt:(NSPoint)point;
- (void)emit:(NSInteger)index;
- (void)reveal:(NSInteger)index;
- (NSRect)screenRectAt:(NSInteger)index;
@end

@implementation FSRailButton
- (BOOL)isAccessibilityElement { return YES; }
- (NSAccessibilityRole)accessibilityRole { return NSAccessibilityButtonRole; }
- (id)accessibilityParent { return self.owner; }
- (NSString *)accessibilityLabel {
    return self.index < (NSInteger)self.owner.items.count ? self.owner.items[self.index].access : @"";
}
- (NSRect)accessibilityFrame { return [self.owner screenRectAt:self.index]; }
- (BOOL)isAccessibilitySelected {
    return self.index < (NSInteger)self.owner.items.count && self.owner.items[self.index].lit;
}
- (BOOL)isAccessibilityEnabled { return !self.owner.disabled && !self.owner.hidden; }
- (BOOL)accessibilityPerformPress {
    if (![self isAccessibilityEnabled]) return NO;
    [self.owner reveal:self.index];
    [self.owner emit:self.index];
    return YES;
}
@end

@implementation FSRailView
- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return NO; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }

- (CGRect)plateAt:(NSInteger)index {
    CGRect p = self.items[index].plate;
    return CGRectMake((p.origin.x - self.origin.x) * self.scale, (p.origin.y - self.origin.y) * self.scale,
                      p.size.width * self.scale, p.size.height * self.scale);
}

- (NSInteger)indexAt:(NSPoint)point {
    if (!NSPointInRect(point, self.bounds)) return -1;
    for (NSInteger i = 0; i < (NSInteger)self.items.count; i++)
        if (CGRectContainsPoint([self plateAt:i], point)) return i;
    return -1;
}

// Keep the window drag strip reachable outside the plates.
- (NSView *)hitTest:(NSPoint)point {
    if (self.hidden || self.disabled) return nil;
    NSPoint local = [self convertPoint:point fromView:self.superview];
    if (NSApp.currentEvent.type == NSEventTypeScrollWheel && NSPointInRect(local, self.bounds)) return self;
    return [self indexAt:local] >= 0 ? self : nil;
}

- (void)emit:(NSInteger)index {
    if (!self.hidden && !self.disabled && index >= 0 && index < (NSInteger)self.items.count && self.notify) self.notify(self.items[index].rid);
}

- (NSRect)screenRectAt:(NSInteger)index {
    if (index < 0 || index >= (NSInteger)self.items.count || !self.window) return NSZeroRect;
    return [self.window convertRectToScreen:[self convertRect:[self plateAt:index] toView:nil]];
}

- (NSArray *)accessibilityChildren {
    if (!self.buttons) {
        NSMutableArray *buttons = [NSMutableArray new];
        for (NSInteger i = 0; i < (NSInteger)self.items.count; i++) {
            FSRailButton *b = [FSRailButton new];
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
    if (self.disabled) return;
    for (NSInteger i = 0; i < (NSInteger)self.items.count; i++)
        [self addCursorRect:[self plateAt:i] cursor:NSCursor.pointingHandCursor];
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
    if (self.window && !self.hidden && !self.disabled) {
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

// Bounds scrolling keeps the same logical item rectangles for painting,
// pointer events, tooltips, VoiceOver and keyboard navigation.
- (CGFloat)maximumOffset {
    if (!self.items.count) return 0;
    CGRect last = [self plateAt:(NSInteger)self.items.count - 1];
    return MAX(0, CGRectGetMaxY(last) + 8 * self.scale - NSHeight(self.bounds));
}

- (void)scrollToOffset:(CGFloat)offset {
    CGFloat y = MIN(MAX(0, offset), [self maximumOffset]);
    if (fabs(NSMinY(self.bounds) - y) < 0.001) return;
    [self setBoundsOrigin:NSMakePoint(0, y)];
    [self.window invalidateCursorRectsForView:self];
    [self trackPointer];
    [self setNeedsDisplay:YES];
}

- (void)reveal:(NSInteger)index {
    if (index < 0 || index >= (NSInteger)self.items.count) return;
    NSRect plate = NSInsetRect([self plateAt:index], 0, -8 * self.scale);
    [self scrollToOffset:MIN(NSMinY(plate), MAX(NSMinY(self.bounds), NSMaxY(plate) - NSHeight(self.bounds)))];
}

- (BOOL)acceptsFirstResponder { return !self.disabled && !self.hidden && self.items.count > 0; }

- (BOOL)becomeFirstResponder {
    if (![super becomeFirstResponder]) return NO;
    self.keyboardIndex = self.window.keyViewSelectionDirection == NSSelectingPrevious ? (NSInteger)self.items.count - 1 : 0;
    [self reveal:self.keyboardIndex];
    [self setNeedsDisplay:YES];
    return YES;
}

- (BOOL)resignFirstResponder {
    [self setNeedsDisplay:YES];
    return [super resignFirstResponder];
}

- (void)keyDown:(NSEvent *)event {
    if (self.disabled || !self.items.count || (event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl | NSEventModifierFlagOption))) {
        [super keyDown:event];
        return;
    }
    NSInteger next = self.keyboardIndex;
    switch (event.keyCode) {
        case 126: next--; break;
        case 125: next++; break;
        case 115: next = 0; break;
        case 119: next = (NSInteger)self.items.count - 1; break;
        case 48:
            if (event.modifierFlags & NSEventModifierFlagShift) next--;
            else next++;
            break;
        case 36: case 49: case 76:
            if (!event.isARepeat) [self emit:next];
            return;
        default: [super keyDown:event]; return;
    }
    if (next < 0) { [self.window selectPreviousKeyView:self]; return; }
    if (next >= (NSInteger)self.items.count) { [self.window selectNextKeyView:self]; return; }
    self.keyboardIndex = next;
    [self reveal:next];
    [self setNeedsDisplay:YES];
    NSAccessibilityPostNotification([self accessibilityChildren][next], NSAccessibilityFocusedUIElementChangedNotification);
}

// A discrete wheel over the avatar still cycles accounts. Trackpad gestures
// over any plate, and the wheel elsewhere, scroll a short rail.
- (void)scrollWheel:(NSEvent *)event {
    NSInteger index = [self indexAt:[self convertPoint:event.locationInWindow fromView:nil]];
    if (!self.hidden && !self.disabled && index >= 0 && self.items[index].avatar && !event.hasPreciseScrollingDeltas && event.scrollingDeltaY != 0) {
        if (self.notify) self.notify(event.scrollingDeltaY < 0 ? kWheelNext : kWheelBack);
        return;
    }
    if (!self.disabled && [self maximumOffset] > 0) {
        CGFloat step = event.hasPreciseScrollingDeltas ? 1 : 24 * self.scale;
        [self scrollToOffset:NSMinY(self.bounds) - event.scrollingDeltaY * step];
        return;
    }
    [super scrollWheel:event];
}

// The picture at the size drawn, decoded off the main thread; one is kept.
- (NSImage *)pictureAt:(NSString *)path pixels:(CGFloat)pixels {
    NSString *key = [NSString stringWithFormat:@"%@@%d", path, (int)pixels];
    if ([key isEqualToString:self.pictureKey]) return self.picture;
    self.pictureKey = key;
    self.picture = nil;
    __weak FSRailView *weak = self;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSImage *image = nil;
        CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path], NULL);
        if (source) {
            NSDictionary *options = @{
                (id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
                (id)kCGImageSourceCreateThumbnailWithTransform : @YES,
                (id)kCGImageSourceThumbnailMaxPixelSize : @(pixels),
                (id)kCGImageSourceShouldCacheImmediately : @YES,
            };
            CGImageRef cg = CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef)options);
            if (cg) {
                image = [[NSImage alloc] initWithCGImage:cg size:NSMakeSize(CGImageGetWidth(cg), CGImageGetHeight(cg))];
                CGImageRelease(cg);
            }
            CFRelease(source);
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            FSRailView *view = weak;
            if (!view || ![view.pictureKey isEqualToString:key]) return;
            view.picture = image;
            [view setNeedsDisplay:YES];
        });
    });
    return nil;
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

// A mask of a destination's icon at a pixel size. Few and small: nine icons at
// the resting and pressed sizes, per scale.
- (CGImageRef)maskForId:(int)rid pixels:(CGFloat)pixels {
    NSString *key = [NSString stringWithFormat:@"%d@%d", rid, (int)pixels];
    id hit = self.masks[key];
    if (hit) return hit == NSNull.null ? NULL : (__bridge CGImageRef)hit;
    CGImageRef mask = NULL;
    NSData *data = self.icons[@(rid)];
    if (data) {
        NSImage *image = [[NSImage alloc] initWithData:data];
        if (image.isValid) {
            NSRect rect = NSMakeRect(0, 0, pixels, pixels);
            mask = [image CGImageForProposedRect:&rect context:nil hints:nil];
        }
    }
    self.masks[key] = mask ? (__bridge id)mask : NSNull.null;
    return mask;
}

static void fillPill(CGContextRef cg, CGRect rect, CGFloat radius, NSColor *color) {
    CGPathRef path = CGPathCreateWithRoundedRect(rect, radius, radius, NULL);
    CGContextSetFillColorWithColor(cg, color.CGColor);
    CGContextAddPath(cg, path);
    CGContextFillPath(cg);
    CGPathRelease(path);
}

// Our avatar: the picture, or the placeholder on its colour, and the dot.
- (void)drawAvatar:(FSRailData *)d in:(CGRect)rect context:(CGContextRef)cg unit:(CGFloat)unit {
    CGFloat side = rect.size.width;
    CGContextSaveGState(cg);
    CGContextAddEllipseInRect(cg, rect);
    CGContextClip(cg);
    NSImage *image = d.picture.length ? [self pictureAt:d.picture pixels:ceil(side * unit)] : nil;
    if (image) {
        NSSize size = image.size;
        CGFloat edge = MIN(size.width, size.height);
        NSRect from = NSMakeRect((size.width - edge) / 2, (size.height - edge) / 2, edge, edge);
        [image drawInRect:rect fromRect:from operation:NSCompositingOperationSourceOver fraction:1
           respectFlipped:YES hints:@{NSImageHintInterpolation : @(NSImageInterpolationHigh)}];
    } else {
        CGContextSetFillColorWithColor(cg, rcol(d->fill).CGColor);
        CGContextFillRect(cg, rect);
        NSColor *white = NSColor.whiteColor;
        if (d.avatarIcon.length) {
            CGFloat glyph = side * 0.5;
            CGRect box = CGRectMake(CGRectGetMidX(rect) - glyph / 2, CGRectGetMidY(rect) - glyph / 2, glyph, glyph);
            CGImageRef mask = [self maskForData:d.avatarIcon pixels:ceil(glyph * unit)];
            if (mask) {
                CGContextSaveGState(cg);
                CGContextTranslateCTM(cg, box.origin.x, box.origin.y + glyph);
                CGContextScaleCTM(cg, 1, -1);
                CGContextClipToMask(cg, CGRectMake(0, 0, glyph, glyph), mask);
                CGContextSetFillColorWithColor(cg, white.CGColor);
                CGContextFillRect(cg, CGRectMake(0, 0, glyph, glyph));
                CGContextRestoreGState(cg);
            }
        } else if (d.initials.length) {
            NSDictionary *attrs = @{
                NSFontAttributeName: [NSFont systemFontOfSize:side * 0.38 weight:NSFontWeightSemibold],
                NSForegroundColorAttributeName: white,
            };
            NSSize text = [d.initials sizeWithAttributes:attrs];
            [d.initials drawAtPoint:NSMakePoint(CGRectGetMidX(rect) - text.width / 2, CGRectGetMidY(rect) - text.height / 2)
                     withAttributes:attrs];
        }
    }
    CGContextRestoreGState(cg);
    if (d.hasDot) {
        // Ringed in the panel's colour so it reads on any picture.
        CGPoint at = CGPointMake(CGRectGetMaxX(rect) - 3, CGRectGetMinY(rect) + 3);
        CGContextSetFillColorWithColor(cg, rcol(d->ring).CGColor);
        CGContextFillEllipseInRect(cg, CGRectMake(at.x - kAvatarDotRing, at.y - kAvatarDotRing, kAvatarDotRing * 2, kAvatarDotRing * 2));
        CGContextSetFillColorWithColor(cg, rcol(self.style.accent).CGColor);
        CGContextFillEllipseInRect(cg, CGRectMake(at.x - kAvatarDot, at.y - kAvatarDot, kAvatarDot * 2, kAvatarDot * 2));
    }
}

// A glyph's mask at a pixel size, cached by its bytes.
- (CGImageRef)maskForData:(NSData *)data pixels:(CGFloat)pixels {
    NSString *key = [NSString stringWithFormat:@"d%lu@%d", (unsigned long)data.hash, (int)pixels];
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

- (void)drawRect:(NSRect)dirty {
    CGContextRef cg = NSGraphicsContext.currentContext.CGContext;
    FSRailStyle st = self.style;
    CGFloat s = self.scale;
    CGContextSaveGState(cg);
    CGContextScaleCTM(cg, s, s);
    CGFloat unit = s * self.backing;
    for (NSInteger i = 0; i < (NSInteger)self.items.count; i++) {
        FSRailData *d = self.items[i];
        CGRect plate = CGRectMake(d.plate.origin.x - self.origin.x, d.plate.origin.y - self.origin.y,
                                  d.plate.size.width, d.plate.size.height);
        BOOL focused = self.window.firstResponder == self && self.keyboardIndex == i;
        if (d.avatar) {
            if (focused) {
                CGContextSetStrokeColorWithColor(cg, NSColor.keyboardFocusIndicatorColor.CGColor);
                CGContextSetLineWidth(cg, 2.0);
                CGContextStrokeEllipseInRect(cg, CGRectInset(plate, -2, -2));
            }
            [self drawAvatar:d in:plate context:cg unit:unit];
            continue;
        }
        BOOL hot = i == self.hovered || focused;
        if (d.lit || hot) {
            const uint8_t *fill = d.lit ? st.selected_fill : st.hover_fill;
            if (st.vibrant) {
                fillPill(cg, plate, kRadius, rcol(fill));
            } else {
                CGContextSaveGState(cg);
                CGContextSetShadowWithColor(cg, CGSizeMake(0, -2 * s), 6 * s, rcol(st.shadow).CGColor);
                fillPill(cg, plate, kRadius, rcol(fill));
                CGContextRestoreGState(cg);
                fillPill(cg, CGRectOffset(plate, 0, -1), kRadius, rcol(d.lit ? st.selected_edge : st.hover_edge));
                fillPill(cg, plate, kRadius, rcol(fill));
            }
        }
        if (focused) {
            CGPathRef outline = CGPathCreateWithRoundedRect(CGRectInset(plate, -2, -2), kRadius + 2, kRadius + 2, NULL);
            CGContextSetStrokeColorWithColor(cg, NSColor.keyboardFocusIndicatorColor.CGColor);
            CGContextSetLineWidth(cg, 2);
            CGContextAddPath(cg, outline);
            CGContextStrokePath(cg);
            CGPathRelease(outline);
        }
        CGFloat side = (i == self.pressed && i == self.hovered) ? kIcon * kPressed : kIcon;
        CGRect icon = CGRectMake(CGRectGetMidX(plate) - side / 2, CGRectGetMidY(plate) - side / 2, side, side);
        CGImageRef mask = [self maskForId:d.rid pixels:ceil(side * unit)];
        if (mask) {
            CGContextSaveGState(cg);
            CGContextTranslateCTM(cg, icon.origin.x, icon.origin.y + side);
            CGContextScaleCTM(cg, 1, -1);
            CGContextClipToMask(cg, CGRectMake(0, 0, side, side), mask);
            CGContextSetFillColorWithColor(cg, rcol(d.lit || hot ? st.text : st.secondary).CGColor);
            CGContextFillRect(cg, CGRectMake(0, 0, side, side));
            CGContextRestoreGState(cg);
        }
        if (d.hasBadge) {
            const uint8_t *ring = d.lit ? d->ringLit : (hot ? d->ringHover : d->ringRest);
            CGRect outer = CGRectMake(d.outer.origin.x - self.origin.x, d.outer.origin.y - self.origin.y,
                                      d.outer.size.width, d.outer.size.height);
            CGRect inner = CGRectInset(outer, kRing, kRing);
            if (ring[3]) fillPill(cg, outer, outer.size.height / 2, rcol(ring));
            fillPill(cg, inner, inner.size.height / 2, rcol(st.accent));
            NSDictionary *attrs = @{
                NSFontAttributeName: [NSFont systemFontOfSize:9 weight:NSFontWeightSemibold],
                NSForegroundColorAttributeName: rcol(st.on_accent),
            };
            NSSize size = [d.badgeText sizeWithAttributes:attrs];
            [d.badgeText drawAtPoint:NSMakePoint(CGRectGetMidX(inner) - size.width / 2,
                                                 CGRectGetMidY(inner) - size.height / 2)
                      withAttributes:attrs];
        }
    }
    CGContextRestoreGState(cg);
}
@end

static char railKey;

static FSRailView *railFor(NSView *host, BOOL create, __unused FSRailEvent notify) {
    FSRailView *view = objc_getAssociatedObject(host, &railKey);
    if (view || !create) return view;
    view = [[FSRailView alloc] initWithFrame:NSZeroRect];
    view.hovered = view.pressed = -1;
    view.clipsToBounds = YES;
    view.scale = 1;
    view.backing = 1;
    view.masks = [NSMutableDictionary new];
    view.icons = [NSMutableDictionary new];
    view.items = @[];
    [host addSubview:view];
    objc_setAssociatedObject(host, &railKey, view, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return view;
}

// Hides the rail (the frame is NULL), or lays it out and updates what changed.
bool fs_rail(void *hostView, const FSRailFrame *f, FSRailEvent notify) {
    NSView *host = (__bridge NSView *)hostView;
    NSWindow *window = host.window;
    FSRailView *view = railFor(host, f && window, notify);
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
    BOOL changed = rescaled || moved || view.signature != f->signature;
    if (changed) {
        NSMutableArray *items = [NSMutableArray arrayWithCapacity:f->count];
        for (size_t i = 0; i < f->count; i++) {
            const FSRailItem *it = &f->items[i];
            FSRailData *d = [FSRailData new];
            d.rid = it->id;
            d.lit = it->lit;
            d.hasBadge = it->has_badge;
            d.plate = CGRectMake(it->plate[0], it->plate[1], it->plate[2], it->plate[3]);
            d.badge = CGRectMake(it->badge[0], it->badge[1], it->badge[2], it->badge[3]);
            d.outer = CGRectMake(it->outer[0], it->outer[1], it->outer[2], it->outer[3]);
            memcpy(d->ringRest, it->ring_rest, 4);
            memcpy(d->ringHover, it->ring_hover, 4);
            memcpy(d->ringLit, it->ring_lit, 4);
            d.badgeText = rstr(it->badge_text);
            d.tooltip = rstr(it->tooltip);
            d.access = rstr(it->access);
            d.avatar = it->avatar;
            if (it->avatar) {
                d.hasDot = it->has_dot;
                memcpy(d->fill, it->fill, 4);
                memcpy(d->ring, it->ring, 4);
                d.picture = rstr(it->picture);
                d.initials = rstr(it->initials);
                if (it->icon.ptr && it->icon.len) d.avatarIcon = [NSData dataWithBytes:it->icon.ptr length:it->icon.len];
            } else if (it->icon.ptr && ![view.icons[@(it->id)] length]) {
                view.icons[@(it->id)] = [NSData dataWithBytes:it->icon.ptr length:it->icon.len];
                [view.masks removeAllObjects];
            }
            [items addObject:d];
        }
        view.items = items;
        view.keyboardIndex = MIN(view.keyboardIndex, (NSInteger)items.count - 1);
        [view scrollToOffset:NSMinY(view.bounds)];
        if (view.window.firstResponder == view) [view reveal:view.keyboardIndex];
        view.buttons = nil;
        view.signature = f->signature;
        [view removeAllToolTips];
        for (NSInteger i = 0; i < (NSInteger)items.count; i++)
            [view addToolTipRect:[view plateAt:i] owner:view userData:(void *)(intptr_t)i];
        [window invalidateCursorRectsForView:view];
        [view setNeedsDisplay:YES];
        NSAccessibilityPostNotification(view, NSAccessibilityLayoutChangedNotification);
    }
    view.hidden = NO;
    if (view.disabled != f->disabled) {
        view.disabled = f->disabled;
        view.alphaValue = view.disabled ? 0.45 : 1.0;
        if (view.disabled) view.pressed = -1;
        [window invalidateCursorRectsForView:view];
    }
    [view trackPointer];
    return true;
}

void fs_rail_remove(void *hostView) {
    NSView *host = (__bridge NSView *)hostView;
    FSRailView *view = objc_getAssociatedObject(host, &railKey);
    if (!view) return;
    view.notify = NULL;
    [view removeFromSuperview];
    objc_setAssociatedObject(host, &railKey, nil, OBJC_ASSOCIATION_ASSIGN);
}

// The rail as drawn, premultiplied RGBA at the window's pixel scale, for the
// demo's screenshots. Origin in the host's top-left space, in pixels.
bool fs_rail_snapshot(void *hostView, uint8_t **rgba, int32_t *w, int32_t *h, int32_t *x, int32_t *y) {
    NSView *host = (__bridge NSView *)hostView;
    FSRailView *view = objc_getAssociatedObject(host, &railKey);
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

void fs_rail_free(uint8_t *rgba) { free(rgba); }
