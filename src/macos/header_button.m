#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// A borderless button inherits the sidebar's material. Only the glyph
// changes colour on hover or keyboard focus, just like its neighbour.
@interface FSHeaderButton : NSButton
@property(nonatomic, strong) NSTrackingArea *tracking;
@property(nonatomic, strong) NSColor *normalInk;
@property(nonatomic, strong) NSColor *hoverInk;
@property(nonatomic) BOOL hovered;
@property(nonatomic) BOOL keyboardFocus;
@property(nonatomic) CGFloat iconSize;
@property(nonatomic) void (*invokeAction)(void);
@end

@implementation FSHeaderButton
- (BOOL)acceptsFirstResponder { return NO; } // The shared Tab order owns focus.
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (void)invokeButton:(id)sender { self.invokeAction(); }

- (void)updateInk {
    NSColor *color = self.hovered || self.keyboardFocus ? self.hoverInk : self.normalInk;
    if (![self.contentTintColor isEqual:color]) self.contentTintColor = color;
}
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (self.tracking) [self removeTrackingArea:self.tracking];
    self.tracking = [[NSTrackingArea alloc] initWithRect:NSZeroRect
        options:NSTrackingMouseEnteredAndExited | NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect
        owner:self userInfo:nil];
    [self addTrackingArea:self.tracking];
    self.hovered = NSPointInRect([self convertPoint:self.window.mouseLocationOutsideOfEventStream
                                          fromView:nil], self.bounds);
    [self updateInk];
}
- (void)mouseEntered:(NSEvent *)event { self.hovered = YES; [self updateInk]; }
- (void)mouseExited:(NSEvent *)event { self.hovered = NO; [self updateInk]; }

- (void)resizeIcon:(BOOL)pressed {
    CGFloat side = self.iconSize * (pressed ? 0.92 : 1.0);
    self.image.size = NSMakeSize(side, side);
    self.needsDisplay = YES;
}
- (void)highlight:(BOOL)flag {
    [super highlight:flag];
    [self resizeIcon:flag];
}
@end

static char buttonKeys[2];
static NSColor *ink(const uint8_t *rgba) {
    return [NSColor colorWithSRGBRed:rgba[0]/255.0 green:rgba[1]/255.0
                                blue:rgba[2]/255.0 alpha:rgba[3]/255.0];
}

bool fs_header_button(void *view, bool sidebar, const double *layout, bool focused,
                 const uint8_t *normal, const uint8_t *hover,
                 const uint8_t *svg, size_t svgLen, const char *label, size_t labelLen,
                 void (*activate)(void)) {
    const void *key = &buttonKeys[sidebar];
    NSView *host = (__bridge NSView *)view;
    FSHeaderButton *button = objc_getAssociatedObject(host, key);
    if (!layout || !host.window) {
        if (button) {
            [button removeFromSuperview];
            objc_setAssociatedObject(host, key, nil, OBJC_ASSOCIATION_ASSIGN);
        }
        return true;
    }
    CGFloat scale = layout[4] / host.window.backingScaleFactor;
    NSRect frame = NSMakeRect(layout[0]*scale, layout[1]*scale, layout[2]*scale, layout[2]*scale);
    if (!host.isFlipped) frame.origin.y = NSHeight(host.bounds) - NSMaxY(frame);
    if (!button) {
        NSImage *image = [[NSImage alloc] initWithData:[NSData dataWithBytes:svg length:svgLen]];
        if (!image.isValid) return false;
        image.template = YES;
        button = [[FSHeaderButton alloc] initWithFrame:frame];
        button.title = @"";
        button.bordered = NO;
        button.imagePosition = NSImageOnly;
        button.imageScaling = NSImageScaleNone;
        button.image = image;
        button.focusRingType = NSFocusRingTypeNone;
        button.target = button;
        button.action = @selector(invokeButton:);
        button.invokeAction = activate;
        [(NSButtonCell *)button.cell setHighlightsBy:NSNoCellMask];
        [host addSubview:button];
        objc_setAssociatedObject(host, key, button, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    if (!NSEqualRects(button.frame, frame)) button.frame = frame;
    if (button.iconSize != layout[3]*scale) {
        button.iconSize = layout[3]*scale;
        [button resizeIcon:NO];
    }
    NSString *name = [[NSString alloc] initWithBytes:label length:labelLen encoding:NSUTF8StringEncoding];
    if (![button.toolTip isEqualToString:name]) {
        button.toolTip = name;
        [button setAccessibilityLabel:name];
    }
    button.normalInk = ink(normal);
    button.hoverInk = ink(hover);
    button.keyboardFocus = focused;
    [button updateInk];
    return true;
}
