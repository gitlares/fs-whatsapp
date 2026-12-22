#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// The macOS 26 SDK has the glass view but lacks the optional macOS 27
// setter. Keep the same runtime availability check on both SDKs.
#if __MAC_OS_X_VERSION_MAX_ALLOWED < 270000
@interface NSGlassEffectView (FSInteractiveGlass)
@property BOOL effectIsInteractive;
@end
#endif

// The open chat's header buttons (call, video, search, more, ...). On macOS 26
// each button is the system's own Liquid Glass: an NSGlassEffectView in one
// NSGlassEffectContainerView, so the system decides blur, tint, transparency
// and its response to the pointer. No alpha or tint is set here. Rust owns the layout.
// The C mirror of these structs lives in header.rs.

typedef struct {
    const uint8_t *ptr;
    size_t len;
} FSHStr;

typedef struct {
    uint8_t id, focus;
    double rect[4];  // the button's slot in logical points, in the window
    uint8_t color[4], hover[4];
    FSHStr tooltip, icon;
} FSHItem;

typedef struct {
    double ppp, glass, icon;
    uint8_t ring[4];
    double ring_width;
} FSHFrame;

typedef void (*FSHEvent)(int id);

static NSColor *hcol(const uint8_t *c) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:c[3] / 255.0];
}

@interface FSHeaderButton : NSButton
@property(nonatomic) int bid;
@property(nonatomic) FSHEvent notify;
@property(nonatomic, strong) NSColor *normalInk, *hoverInk;
@property(nonatomic) BOOL hovered, keyboardFocus;
@property(nonatomic) uint64_t iconKey;
@end

@implementation FSHeaderButton

- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (void)press:(id)sender { if (self.notify) self.notify(self.bid); }
- (void)updateInk {
    NSColor *color = self.hovered || self.keyboardFocus ? self.hoverInk : self.normalInk;
    if (![self.contentTintColor isEqual:color]) self.contentTintColor = color;
}
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *old in self.trackingAreas) [self removeTrackingArea:old];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect
        options:NSTrackingMouseEnteredAndExited | NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect
        owner:self userInfo:nil]];
    self.hovered = self.window && NSPointInRect([self convertPoint:self.window.mouseLocationOutsideOfEventStream
                                                          fromView:nil], self.bounds);
    [self updateInk];
}
- (void)mouseEntered:(NSEvent *)event { self.hovered = YES; [self updateInk]; }
- (void)mouseExited:(NSEvent *)event { self.hovered = NO; [self updateInk]; }
@end

// Takes the pointer only over a glass circle: the window's drag strip around
// the buttons stays reachable.
@interface FSHeaderStrip : NSView
@property(nonatomic, strong) NSMutableDictionary<NSNumber *, NSView *> *glass;
@property(nonatomic, strong) NSMutableDictionary<NSNumber *, FSHeaderButton *> *buttons;
@property(nonatomic, strong) NSView *holder;
@end

@implementation FSHeaderStrip
- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return NO; }
- (NSView *)hitTest:(NSPoint)point {
    if (self.hidden) return nil;
    NSPoint local = [self convertPoint:point fromView:self.superview];
    for (NSNumber *key in self.glass) {
        NSView *glass = self.glass[key];
        NSRect f = glass.frame;
        NSPoint c = NSMakePoint(NSMidX(f), NSMidY(f));
        CGFloat r = NSWidth(f) / 2;
        if (hypot(local.x - c.x, local.y - c.y) <= r) return self.buttons[key];
    }
    return nil;
}
@end

@interface FSHeaderHolder : NSView
@end
@implementation FSHeaderHolder
- (BOOL)isFlipped { return YES; }
@end

static char headerKey;

static FSHeaderStrip *stripFor(NSView *host, BOOL create) {
    FSHeaderStrip *strip = objc_getAssociatedObject(host, &headerKey);
    if (strip || !create) return strip;
    strip = [[FSHeaderStrip alloc] initWithFrame:NSZeroRect];
    strip.glass = [NSMutableDictionary new];
    strip.buttons = [NSMutableDictionary new];
    FSHeaderHolder *holder = [[FSHeaderHolder alloc] initWithFrame:NSZeroRect];
    if (@available(macOS 26.0, *)) {
        NSGlassEffectContainerView *container = [[NSGlassEffectContainerView alloc] initWithFrame:NSZeroRect];
        container.spacing = 0;
        container.contentView = holder;
        container.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        [strip addSubview:container];
    } else {
        [strip addSubview:holder];
    }
    strip.holder = holder;
    [host addSubview:strip];
    objc_setAssociatedObject(host, &headerKey, strip, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return strip;
}

void fs_header_remove(void *hostView) {
    NSView *host = (__bridge NSView *)hostView;
    FSHeaderStrip *strip = objc_getAssociatedObject(host, &headerKey);
    if (!strip) return;
    for (FSHeaderButton *b in strip.buttons.allValues) b.notify = NULL;
    [strip removeFromSuperview];
    objc_setAssociatedObject(host, &headerKey, nil, OBJC_ASSOCIATION_ASSIGN);
}

// Lays the buttons out or removes them all (count 0).
bool fs_header(void *hostView, const FSHFrame *f, const FSHItem *items, size_t count, FSHEvent notify) {
    NSView *host = (__bridge NSView *)hostView;
    NSWindow *window = host.window;
    if (!f || !count || !window) {
        fs_header_remove(hostView);
        return true;
    }
    FSHeaderStrip *strip = stripFor(host, YES);
    if (!strip) return false;
    CGFloat backing = window.backingScaleFactor, scale = f->ppp / backing;
    CGFloat diameter = f->glass * scale;
    // The union of the glass circles, in the host's top-left space.
    NSRect all = NSZeroRect;
    for (size_t i = 0; i < count; i++) {
        const double *r = items[i].rect;
        NSRect g = NSMakeRect((r[0] + r[2] / 2) * scale - diameter / 2, (r[1] + r[3] / 2) * scale - diameter / 2,
                              diameter, diameter);
        all = i ? NSUnionRect(all, g) : g;
    }
    NSRect frame = all;
    if (!host.isFlipped) frame.origin.y = NSHeight(host.bounds) - NSMaxY(frame);
    if (!NSEqualRects(strip.frame, frame)) strip.frame = frame;
    strip.holder.frame = NSMakeRect(0, 0, NSWidth(frame), NSHeight(frame));
    strip.hidden = NO;

    NSMutableSet<NSNumber *> *seen = [NSMutableSet new];
    for (size_t i = 0; i < count; i++) {
        const FSHItem *it = &items[i];
        NSNumber *key = @(it->id);
        [seen addObject:key];
        FSHeaderButton *button = strip.buttons[key];
        NSView *glass = strip.glass[key];
        if (!button) {
            button = [[FSHeaderButton alloc] initWithFrame:NSZeroRect];
            button.bid = it->id;
            button.title = @"";
            button.bordered = NO;
            button.imagePosition = NSImageOnly;
            button.imageScaling = NSImageScaleNone;
            button.focusRingType = NSFocusRingTypeExterior;
            button.wantsLayer = YES;
            button.target = button;
            button.action = @selector(press:);
            [(NSButtonCell *)button.cell setHighlightsBy:NSNoCellMask];
            if (@available(macOS 26.0, *)) {
                NSGlassEffectView *effect = [[NSGlassEffectView alloc] initWithFrame:NSZeroRect];
                if ([effect respondsToSelector:@selector(setEffectIsInteractive:)])
                    effect.effectIsInteractive = YES;
                effect.contentView = button;
                glass = effect;
            } else {
                NSVisualEffectView *material = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
                material.blendingMode = NSVisualEffectBlendingModeWithinWindow;
                material.material = NSVisualEffectMaterialPopover;
                material.wantsLayer = YES;
                material.layer.masksToBounds = YES;
                [material addSubview:button];
                glass = material;
            }
            [strip.holder addSubview:glass];
            strip.glass[key] = glass;
            strip.buttons[key] = button;
        }
        button.notify = notify;
        const double *r = it->rect;
        NSRect g = NSMakeRect((r[0] + r[2] / 2) * scale - diameter / 2 - NSMinX(all),
                              (r[1] + r[3] / 2) * scale - diameter / 2 - NSMinY(all), diameter, diameter);
        if (!NSEqualRects(glass.frame, g)) glass.frame = g;
        if (@available(macOS 26.0, *)) {
            ((NSGlassEffectView *)glass).cornerRadius = diameter / 2;
        } else {
            glass.layer.cornerRadius = diameter / 2;
            button.frame = glass.bounds;
        }
        button.layer.cornerRadius = diameter / 2;
        uint64_t iconKey = ((uint64_t)(uintptr_t)it->icon.ptr << 8) ^ it->icon.len ^ (uint64_t)llround(f->icon * scale * 100);
        if (button.iconKey != iconKey) {
            NSImage *image = [[NSImage alloc] initWithData:[NSData dataWithBytes:it->icon.ptr length:it->icon.len]];
            if (!image.isValid) return false;
            image.template = YES;
            image.size = NSMakeSize(f->icon * scale, f->icon * scale);
            button.image = image;
            button.iconKey = iconKey;
        }
        NSString *name = [[NSString alloc] initWithBytes:it->tooltip.ptr length:it->tooltip.len
                                                encoding:NSUTF8StringEncoding] ?: @"";
        if (![button.toolTip isEqualToString:name]) {
            button.toolTip = name;
            [button setAccessibilityLabel:name];
        }
        button.normalInk = hcol(it->color);
        button.hoverInk = hcol(it->hover);
        button.keyboardFocus = it->focus;
        button.layer.borderWidth = it->focus ? f->ring_width : 0;
        button.layer.borderColor = it->focus ? hcol(f->ring).CGColor : NULL;
        [button updateInk];
    }
    for (NSNumber *key in strip.buttons.allKeys) {
        if ([seen containsObject:key]) continue;
        strip.buttons[key].notify = NULL;
        [strip.glass[key] removeFromSuperview];
        [strip.glass removeObjectForKey:key];
        [strip.buttons removeObjectForKey:key];
    }
    return true;
}
