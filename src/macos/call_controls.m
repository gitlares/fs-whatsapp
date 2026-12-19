#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// The round controls of the call screens (mute, camera, speaker, hang up, the
// arrows that open their device menus, the way back and full screen, and the two
// answers of a ringing call). On macOS 26 each one is the system's own Liquid
// Glass: an NSGlassEffectView in one NSGlassEffectContainerView, so the system
// decides blur, transparency and its response to the pointer. A control may carry
// the palette's colour as the glass's tint (hang up, accept, an engaged toggle):
// that colour is the control's meaning, never an opacity. egui still lays the
// screen out, keeps each control's Tab stop, draws the video and the words, and
// applies the actions. The C mirror of these structs lives in call_controls.rs.

typedef struct {
    const uint8_t *ptr;
    size_t len;
} FSCStr;

typedef struct {
    uint16_t id;
    uint8_t focus, enabled;
    double rect[4];  // the control's slot in egui points, in the window
    double diameter, icon;
    uint8_t ink[4], tint[4];
    FSCStr tooltip, icon_data, menu_title, menu_items; // items joined by U+001F, the first is the default
    int32_t checked; // the menu entry with a check, or -1
} FSCItem;

typedef struct {
    double ppp;
    uint8_t ring[4];
    double ring_width;
} FSCFrame;

typedef void (*FSCEvent)(int id, int sub);

static NSColor *ccol(const uint8_t *c) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:c[3] / 255.0];
}

static NSString *cstr(FSCStr s) {
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}

@interface FSCallButton : NSButton
@property(nonatomic) int bid;
@property(nonatomic) FSCEvent notify;
@property(nonatomic, strong) NSColor *ink;
@property(nonatomic) BOOL hovered, keyboardFocus;
@property(nonatomic) uint64_t iconKey;
@property(nonatomic, copy) NSString *menuTitle;
@property(nonatomic, copy) NSArray<NSString *> *menuItems;
@property(nonatomic) int menuChecked;
@end

@implementation FSCallButton
- (BOOL)acceptsFirstResponder { return NO; } // egui's Tab order owns focus.
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (void)press:(id)sender {
    if (self.menuItems.count) {
        NSMenu *menu = [[NSMenu alloc] initWithTitle:self.menuTitle ?: @""];
        menu.autoenablesItems = NO;
        if (self.menuTitle.length) {
            NSMenuItem *title = [[NSMenuItem alloc] initWithTitle:self.menuTitle action:nil keyEquivalent:@""];
            title.enabled = NO;
            [menu addItem:title];
        }
        for (NSUInteger i = 0; i < self.menuItems.count; i++) {
            NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:self.menuItems[i] action:@selector(picked:) keyEquivalent:@""];
            item.target = self;
            item.tag = (NSInteger)i;
            item.state = (int)i == self.menuChecked ? NSControlStateValueOn : NSControlStateValueOff;
            [menu addItem:item];
        }
        [menu popUpMenuPositioningItem:nil atLocation:NSMakePoint(0, self.isFlipped ? NSMaxY(self.bounds) : 0) inView:self];
        return;
    }
    if (self.notify) self.notify(self.bid, -1);
}
- (void)picked:(NSMenuItem *)item { if (self.notify) self.notify(self.bid, (int)item.tag); }
- (void)updateInk {
    NSColor *color = self.ink;
    if (color && ![self.contentTintColor isEqual:color]) self.contentTintColor = color;
}
@end

// Takes the pointer only over a glass circle, the smallest first so an arrow on
// a control's corner wins over the control: the drag strip and the video behind
// the screen stay with egui.
@interface FSCallStrip : NSView
@property(nonatomic, strong) NSMutableDictionary<NSNumber *, NSView *> *glass;
@property(nonatomic, strong) NSMutableDictionary<NSNumber *, FSCallButton *> *buttons;
@property(nonatomic, strong) NSView *holder;
@end

@implementation FSCallStrip
- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return NO; }
- (NSView *)hitTest:(NSPoint)point {
    if (self.hidden) return nil;
    NSPoint local = [self convertPoint:point fromView:self.superview];
    NSNumber *best = nil;
    CGFloat bestSize = CGFLOAT_MAX;
    for (NSNumber *key in self.glass) {
        NSRect f = self.glass[key].frame;
        NSPoint c = NSMakePoint(NSMidX(f), NSMidY(f));
        if (hypot(local.x - c.x, local.y - c.y) <= NSWidth(f) / 2 && NSWidth(f) < bestSize) {
            best = key;
            bestSize = NSWidth(f);
        }
    }
    return best ? self.buttons[best] : nil;
}
@end

@interface FSCallHolder : NSView
@end
@implementation FSCallHolder
- (BOOL)isFlipped { return YES; }
@end

static char callKey;

static FSCallStrip *callStripFor(NSView *host, BOOL create) {
    FSCallStrip *strip = objc_getAssociatedObject(host, &callKey);
    if (strip || !create) return strip;
    if (@available(macOS 26.0, *)) {} else return nil;
    strip = [[FSCallStrip alloc] initWithFrame:NSZeroRect];
    strip.glass = [NSMutableDictionary new];
    strip.buttons = [NSMutableDictionary new];
    NSGlassEffectContainerView *container = [[NSGlassEffectContainerView alloc] initWithFrame:NSZeroRect];
    container.spacing = 0; // Separate circles: never merged.
    FSCallHolder *holder = [[FSCallHolder alloc] initWithFrame:NSZeroRect];
    container.contentView = holder;
    container.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [strip addSubview:container];
    strip.holder = holder;
    [host addSubview:strip];
    objc_setAssociatedObject(host, &callKey, strip, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return strip;
}

void fs_call_controls_remove(void *hostView) {
    NSView *host = (__bridge NSView *)hostView;
    FSCallStrip *strip = objc_getAssociatedObject(host, &callKey);
    if (!strip) return;
    for (FSCallButton *b in strip.buttons.allValues) b.notify = NULL;
    [strip removeFromSuperview];
    objc_setAssociatedObject(host, &callKey, nil, OBJC_ASSOCIATION_ASSIGN);
}

// Whether the glass exists, for tests and the demo.
bool fs_call_controls_exists(void *hostView) {
    return objc_getAssociatedObject((__bridge NSView *)hostView, &callKey) != nil;
}

// The glass circles' frames in the host's top-left space, as x, y, diameter
// triples, for the demo's checks. Returns how many.
size_t fs_call_controls_frames(void *hostView, double *out, size_t max) {
    FSCallStrip *strip = objc_getAssociatedObject((__bridge NSView *)hostView, &callKey);
    if (!strip) return 0;
    size_t n = 0;
    for (NSNumber *key in strip.glass) {
        if (n >= max) break;
        NSRect f = [strip convertRect:strip.glass[key].frame fromView:strip.holder];
        f = [strip convertRect:f toView:strip.superview];
        out[n * 3] = NSMinX(f);
        out[n * 3 + 1] = NSMinY(f);
        out[n * 3 + 2] = NSWidth(f);
        n++;
    }
    return n;
}

// Lays the controls out, or removes them all (count 0). False when the glass is
// not available, and egui draws the controls.
bool fs_call_controls(void *hostView, const FSCFrame *f, const FSCItem *items, size_t count, FSCEvent notify) {
    NSView *host = (__bridge NSView *)hostView;
    NSWindow *window = host.window;
    if (!f || !count || !window) {
        fs_call_controls_remove(hostView);
        return true;
    }
    FSCallStrip *strip = callStripFor(host, YES);
    if (!strip) return false;
    if (@available(macOS 26.0, *)) {
        CGFloat backing = window.backingScaleFactor, scale = f->ppp / backing;
        NSRect all = NSZeroRect;
        for (size_t i = 0; i < count; i++) {
            const double *r = items[i].rect;
            CGFloat d = items[i].diameter * scale;
            NSRect g = NSMakeRect((r[0] + r[2] / 2) * scale - d / 2, (r[1] + r[3] / 2) * scale - d / 2, d, d);
            all = i ? NSUnionRect(all, g) : g;
        }
        NSRect frame = all;
        if (!host.isFlipped) frame.origin.y = NSHeight(host.bounds) - NSMaxY(frame);
        if (!NSEqualRects(strip.frame, frame)) strip.frame = frame;
        strip.holder.frame = NSMakeRect(0, 0, NSWidth(frame), NSHeight(frame));
        strip.hidden = NO;

        NSMutableSet<NSNumber *> *seen = [NSMutableSet new];
        for (size_t i = 0; i < count; i++) {
            const FSCItem *it = &items[i];
            NSNumber *key = @(it->id);
            [seen addObject:key];
            FSCallButton *button = strip.buttons[key];
            NSGlassEffectView *glass = (NSGlassEffectView *)strip.glass[key];
            if (!button) {
                glass = [[NSGlassEffectView alloc] initWithFrame:NSZeroRect];
                if ([glass respondsToSelector:@selector(setEffectIsInteractive:)])
                    glass.effectIsInteractive = YES;
                button = [[FSCallButton alloc] initWithFrame:NSZeroRect];
                button.bid = it->id;
                button.title = @"";
                button.bordered = NO;
                button.imagePosition = NSImageOnly;
                button.imageScaling = NSImageScaleNone;
                button.focusRingType = NSFocusRingTypeNone;
                button.wantsLayer = YES;
                button.target = button;
                button.action = @selector(press:);
                [(NSButtonCell *)button.cell setHighlightsBy:NSNoCellMask];
                glass.contentView = button;
                [strip.holder addSubview:glass];
                strip.glass[key] = glass;
                strip.buttons[key] = button;
            }
            button.notify = notify;
            CGFloat d = it->diameter * scale;
            const double *r = it->rect;
            NSRect g = NSMakeRect((r[0] + r[2] / 2) * scale - d / 2 - NSMinX(all),
                                  (r[1] + r[3] / 2) * scale - d / 2 - NSMinY(all), d, d);
            if (!NSEqualRects(glass.frame, g)) glass.frame = g;
            glass.cornerRadius = d / 2;
            button.layer.cornerRadius = d / 2;
            NSColor *tint = it->tint[3] ? ccol(it->tint) : nil;
            if (tint ? ![glass.tintColor isEqual:tint] : glass.tintColor != nil) glass.tintColor = tint;
            uint64_t iconKey = ((uint64_t)(uintptr_t)it->icon_data.ptr << 8) ^ it->icon_data.len ^ (uint64_t)llround(it->icon * scale * 100);
            if (button.iconKey != iconKey) {
                NSImage *image = [[NSImage alloc] initWithData:[NSData dataWithBytes:it->icon_data.ptr length:it->icon_data.len]];
                if (!image.isValid) return false;
                image.template = YES;
                image.size = NSMakeSize(it->icon * scale, it->icon * scale);
                button.image = image;
                button.iconKey = iconKey;
            }
            NSString *name = cstr(it->tooltip);
            if (![button.toolTip isEqualToString:name]) {
                button.toolTip = name;
                [button setAccessibilityLabel:name];
            }
            button.enabled = it->enabled != 0;
            button.menuTitle = cstr(it->menu_title);
            NSString *joined = cstr(it->menu_items);
            button.menuItems = joined.length ? [joined componentsSeparatedByString:@"\x1f"] : @[];
            button.menuChecked = it->checked;
            button.ink = ccol(it->ink);
            button.keyboardFocus = it->focus;
            button.layer.borderWidth = it->focus ? f->ring_width : 0;
            button.layer.borderColor = it->focus ? ccol(f->ring).CGColor : NULL;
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
    return false;
}

// The controls as drawn, premultiplied RGBA at the window's pixel scale, for the
// demo's screenshots, which are egui's frame plus each AppKit piece.
bool fs_call_controls_snapshot(void *view, uint8_t **rgba, int32_t *w, int32_t *h, int32_t *x, int32_t *y) {
    NSView *host = (__bridge NSView *)view;
    FSCallStrip *strip = objc_getAssociatedObject(host, &callKey);
    if (!strip || strip.hidden || !host.window) return false;
    CGFloat backing = host.window.backingScaleFactor;
    NSRect bounds = strip.bounds;
    NSBitmapImageRep *rep = [strip bitmapImageRepForCachingDisplayInRect:bounds];
    [strip cacheDisplayInRect:bounds toBitmapImageRep:rep];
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
    NSRect frame = strip.frame;
    CGFloat top = host.isFlipped ? NSMinY(frame) : NSHeight(host.bounds) - NSMaxY(frame);
    *rgba = out;
    *w = width;
    *h = height;
    *x = (int32_t)lrint(NSMinX(frame) * backing);
    *y = (int32_t)lrint(top * backing);
    return true;
}

void fs_call_controls_free(uint8_t *rgba) { free(rgba); }

// Demo checks: the id the pointer would reach at a point (window points from the
// top left), or -1; and a synthetic press of one control, or of a menu entry.
int fs_call_controls_hit(void *hostView, double x, double y) {
    NSView *host = (__bridge NSView *)hostView;
    FSCallStrip *strip = objc_getAssociatedObject(host, &callKey);
    if (!strip) return -1;
    NSPoint point = NSMakePoint(x, host.isFlipped ? y : NSHeight(host.bounds) - y);
    NSView *hit = [strip hitTest:point];
    return [hit isKindOfClass:[FSCallButton class]] ? ((FSCallButton *)hit).bid : -1;
}

bool fs_call_controls_press(void *hostView, int id, int sub) {
    NSView *host = (__bridge NSView *)hostView;
    FSCallStrip *strip = objc_getAssociatedObject(host, &callKey);
    FSCallButton *button = strip.buttons[@(id)];
    if (!button) return false;
    if (sub < 0 && !button.menuItems.count) {
        [button performClick:nil];
    } else if (sub >= 0 && (NSUInteger)sub < button.menuItems.count) {
        NSMenuItem *item = [NSMenuItem new];
        item.tag = sub;
        [button picked:item];
    } else {
        return false;
    }
    return true;
}
