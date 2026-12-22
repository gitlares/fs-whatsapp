#import <AppKit/AppKit.h>
#import <CoreText/CoreText.h>
#import <ImageIO/ImageIO.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>
#include "chat_list.h"

// The main chat list: an NSScrollView holding an NSTableView whose rows are
// reused. Rust owns the chats, the selection and every action. This file only
// draws the rows it is handed, in the measures of ui/chats.rs (`row_layout`),
// and reports clicks and keys. Lengths are logical points: a row view scales its
// context by `scale` (logical points to view points) before it draws.

static const CGFloat kDividerHeight = 9, kLinkHeight = 36, kButtonSide = 34, kButtonInset = 30;
static const CGFloat kRowHeight = 68, kAvatar = 48, kAvatarCenter = 38, kTextLeft = 76,
                     kRightInset = 14, kNameTop = 14, kLineTop = 38, kNameSize = 13.5,
                     kLineSize = 13, kStampSize = 11.5;
// How many avatars stay decoded: the rows on screen and a margin.
static const NSUInteger kAvatarLimit = 96;

static NSString *str(FSStr s) {
    if (!s.ptr || !s.len) return @"";
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}

static NSColor *col(const uint8_t *c) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:c[3] / 255.0];
}

static NSFont *font(CGFloat size, int weight) {
    NSFontWeight w = weight == 2 ? NSFontWeightSemibold : weight == 1 ? NSFontWeightMedium : NSFontWeightRegular;
    return [NSFont systemFontOfSize:size weight:w];
}

static NSDictionary *attrs(NSFont *f, NSColor *c) {
    return @{NSFontAttributeName : f, NSForegroundColorAttributeName : c,
             (__bridge id)kCTForegroundColorAttributeName : (__bridge id)c.CGColor};
}

// One line, cut at `width` by an ellipsis, with its baseline `ascent` under `top`.
static CGFloat drawLine(CGContextRef cg, NSAttributedString *text, CGFloat x, CGFloat top, CGFloat ascent,
                        CGFloat width, BOOL measureOnly) {
    if (!text.length) return 0;
    CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)text);
    double w = CTLineGetTypographicBounds(line, NULL, NULL, NULL);
    if (w > width) {
        NSDictionary *last = [text attributesAtIndex:text.length - 1 effectiveRange:NULL];
        NSAttributedString *dots = [[NSAttributedString alloc] initWithString:@"…" attributes:last];
        CTLineRef token = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)dots);
        CTLineRef cut = CTLineCreateTruncatedLine(line, MAX(width, 0), kCTLineTruncationEnd, token);
        CFRelease(token);
        if (cut) {
            CFRelease(line);
            line = cut;
            w = CTLineGetTypographicBounds(line, NULL, NULL, NULL);
        }
    }
    if (!measureOnly) {
        CGContextSaveGState(cg);
        // AppKit can leave a vertically flipped text matrix after drawing
        // another native control. Core Text needs just the row's baseline flip.
        CGAffineTransform inherited = CGContextGetTextMatrix(cg);
        CGContextTranslateCTM(cg, x, top + ascent);
        CGContextScaleCTM(cg, 1, -1);
        CGContextSetTextMatrix(cg, CGAffineTransformIdentity);
        CGContextSetTextPosition(cg, 0, 0);
        CTLineDraw(line, cg);
        CGContextSetTextMatrix(cg, inherited);
        CGContextRestoreGState(cg);
    }
    CFRelease(line);
    return w;
}

static NSAttributedString *plain(NSString *s, CGFloat size, int weight, NSColor *c) {
    return [[NSAttributedString alloc] initWithString:s attributes:attrs(font(size, weight), c)];
}

// ---------------------------------------------------------------------------
// Row data

@interface FSRowData : NSObject
@property(nonatomic, copy) NSString *rid, *title, *stamp, *tooltip, *access, *picture, *initials, *badgeText, *community;
@property(nonatomic, strong) NSAttributedString *preview;
@property(nonatomic, strong) NSColor *avatarFill, *nameInk, *stampInk, *communityInk, *tickInk;
@property(nonatomic) uint8_t placeholder, flags, badge, tick, kind, extra, glyph, button;
@property(nonatomic, copy) NSString *voiceTip, *buttonTip, *tail, *accountPicture, *accountName;
@property(nonatomic, strong) NSColor *accountFill;
@property(nonatomic, strong) NSColor *ringInk, *glyphInk, *tailInk, *buttonInk, *buttonHoverInk;
// The labels the chat wears: each one's name and colour, in order.
@property(nonatomic, copy) NSArray<NSString *> *dotNames;
@property(nonatomic, copy) NSArray<NSColor *> *dotColors;
@end
@implementation FSRowData
@end

static FSRowData *makeRow(const FSRow *r) {
    FSRowData *d = [FSRowData new];
    d.rid = str(r->id);
    d.title = str(r->title);
    d.stamp = str(r->stamp);
    d.tooltip = str(r->tooltip);
    d.access = str(r->access);
    d.picture = str(r->picture);
    d.initials = str(r->initials);
    d.badgeText = str(r->badge_text);
    d.community = str(r->community);
    d.avatarFill = col(r->avatar_fill);
    d.nameInk = col(r->name_rgba);
    d.stampInk = col(r->stamp_rgba);
    d.communityInk = col(r->community_rgba);
    d.tickInk = col(r->tick_rgba);
    d.placeholder = r->placeholder;
    d.flags = r->flags;
    d.badge = r->badge;
    d.tick = r->tick;
    d.kind = r->kind;
    d.extra = r->extra;
    d.glyph = r->glyph;
    d.button = r->button;
    d.accountName = str(r->account_name);
    d.accountPicture = str(r->account_picture);
    d.accountFill = col(r->account_fill);
    d.voiceTip = str(r->voice_tip);
    d.buttonTip = str(r->button_tip);
    d.tail = str(r->tail);
    d.ringInk = col(r->ring);
    d.glyphInk = col(r->glyph_rgba);
    d.tailInk = col(r->tail_rgba);
    d.buttonInk = col(r->button_rgba);
    d.buttonHoverInk = col(r->button_hover_rgba);
    NSMutableAttributedString *preview = [NSMutableAttributedString new];
    for (size_t i = 0; i < r->run_count; i++) {
        const FSRun *run = &r->runs[i];
        [preview appendAttributedString:plain(str(run->text), kLineSize, run->weight, col(run->rgba))];
    }
    d.preview = preview;
    NSMutableArray *names = [NSMutableArray new], *colors = [NSMutableArray new];
    for (size_t i = 0; i < r->dot_count; i++) {
        [names addObject:str(r->dots[i].name)];
        [colors addObject:col(r->dots[i].rgba)];
    }
    d.dotNames = names;
    d.dotColors = colors;
    return d;
}

// ---------------------------------------------------------------------------
// Avatars: decoded at the size drawn, never more than `kAvatarLimit` of them.

@class FSListController;
static NSCache<NSString *, NSImage *> *avatarCache;
static NSMutableSet<NSString *> *avatarLoading;
static __weak FSListController *activeController;

static NSImage *avatarImage(NSString *path, CGFloat pixels, void (^loaded)(void)) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        avatarCache = [NSCache new];
        avatarCache.countLimit = kAvatarLimit;
        avatarLoading = [NSMutableSet new];
    });
    NSString *key = [NSString stringWithFormat:@"%@@%d", path, (int)pixels];
    NSImage *hit = [avatarCache objectForKey:key];
    if (hit) return hit;
    if ([avatarLoading containsObject:key]) return nil;
    [avatarLoading addObject:key];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSImage *image = nil;
        NSURL *url = [NSURL fileURLWithPath:path];
        CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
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
            [avatarLoading removeObject:key];
            if (image) [avatarCache setObject:image forKey:key cost:0];
            loaded();
        });
    });
    return nil;
}

// ---------------------------------------------------------------------------
// The controller

// A label's dot: it takes the hover for its tooltip and hands every click to the row.
@interface FSDotView : NSView
@end
@implementation FSDotView
- (BOOL)mouseDownCanMoveWindow { return NO; }
@end

// A page row's trailing button: hover and clicks stay with the row, which draws
// it and tells it from the row by position; this view gives it a tooltip and a
// VoiceOver button of its own.
@interface FSButtonView : FSDotView
@property(nonatomic, copy) void (^press)(void);
@end
@implementation FSButtonView
- (BOOL)accessibilityPerformPress {
    if (self.press) self.press();
    return YES;
}
@end

@interface FSChatRowView : NSView
@property(nonatomic, strong) FSRowData *data;
@property(nonatomic, weak) FSListController *owner;
@property(nonatomic) BOOL hovered, selected, pressed;
// Where the label dots were last drawn, in logical points, with what a tooltip over each says.
@property(nonatomic, strong) NSMutableArray<NSValue *> *dotRects;
@property(nonatomic, strong) NSMutableArray<NSString *> *dotTips;
@property(nonatomic, copy) NSString *tipSignature;
@property(nonatomic, strong) NSMutableArray<FSDotView *> *dotViews;
// The trailing button (page rows): a view of its own for the tooltip and VoiceOver.
@property(nonatomic, strong) FSButtonView *buttonView;
@property(nonatomic) BOOL buttonHovered;
@property(nonatomic, strong) NSButton *voiceButton, *videoButton;
- (void)refresh;
@end

@interface FSChatTable : NSTableView
@property(nonatomic, weak) FSListController *owner;
@property(nonatomic) BOOL programmatic;
// Follow the identity, never a recycled row index, while choosing a caller.
@property(nonatomic, copy) NSString *contact;
@property(nonatomic) BOOL video;
@end

@interface FSListController : NSObject <NSTableViewDataSource, NSTableViewDelegate>
@property(nonatomic, strong) NSScrollView *scroll;
@property(nonatomic, strong) FSChatTable *table;
@property(nonatomic, strong) NSArray<FSRowData *> *rows;
@property(nonatomic) NSInteger rowStart, total;
@property(nonatomic, copy) NSString *selected;
@property(nonatomic) CGFloat scale, backing;
@property(nonatomic) FSStyle style;
@property(nonatomic, strong) NSArray<NSData *> *iconData;
@property(nonatomic, strong) NSMutableDictionary<NSString *, id> *masks;
@property(nonatomic) FSListEvent notify;
@property(nonatomic, weak) NSView *host;
@property(nonatomic) NSInteger lastFirst, lastCount;
@property(nonatomic) NSUInteger kindSignature;
@property(nonatomic) NSUInteger chatsHeading, messagesHeading, contactsHeading;
- (void)emit:(int)kind text:(NSString *)text a:(double)a b:(double)b;
- (CGImageRef)maskForIcon:(int)icon pixels:(CGFloat)pixels;
- (NSPoint)logicalPoint:(NSEvent *)event;
- (void)visibleFirst:(NSInteger *)first count:(NSInteger *)count;
- (void)avatarLoaded;
@end

static void fillCircle(CGContextRef cg, CGPoint c, CGFloat r, NSColor *color) {
    CGContextSetFillColorWithColor(cg, color.CGColor);
    CGContextFillEllipseInRect(cg, CGRectMake(c.x - r, c.y - r, 2 * r, 2 * r));
}

static void fillPill(CGContextRef cg, CGRect rect, CGFloat radius, NSColor *color) {
    CGPathRef path = CGPathCreateWithRoundedRect(rect, radius, radius, NULL);
    CGContextSetFillColorWithColor(cg, color.CGColor);
    CGContextAddPath(cg, path);
    CGContextFillPath(cg);
    CGPathRelease(path);
}

static void strokeTicks(CGContextRef cg, CGRect rect, int tick, NSColor *color) {
    // Message marks use the same 24-unit grid as the row icons.
    static const CGPoint one[] = {{4.75, 13}, {9.25, 17.5}, {19.25, 6.5}};
    static const CGPoint twoA[] = {{1.5, 13}, {6, 17.5}, {16, 6.5}};
    static const CGPoint twoB[] = {{11.2, 16.2}, {12.5, 17.5}, {22.5, 6.5}};
    static const CGPoint clock[] = {{12, 6}, {12, 12}, {16, 14}};
    static const CGPoint bang[] = {{12, 8}, {12, 12}};
    CGFloat side = rect.size.width, unit = side / 24.0, width = MAX(side / 12.0, 1.0);
    CGContextSaveGState(cg);
    CGContextSetStrokeColorWithColor(cg, color.CGColor);
    CGContextSetFillColorWithColor(cg, color.CGColor);
    CGContextSetLineWidth(cg, width);
    CGContextSetLineCap(cg, kCGLineCapRound);
    CGContextSetLineJoin(cg, kCGLineJoinRound);
    CGContextTranslateCTM(cg, rect.origin.x, rect.origin.y);
    CGContextScaleCTM(cg, unit, unit);
    CGContextSetLineWidth(cg, width / unit);
    void (^path)(const CGPoint *, int) = ^(const CGPoint *p, int n) {
        CGContextBeginPath(cg);
        CGContextMoveToPoint(cg, p[0].x, p[0].y);
        for (int i = 1; i < n; i++) CGContextAddLineToPoint(cg, p[i].x, p[i].y);
        CGContextStrokePath(cg);
    };
    if (tick == 1 || tick == 4) {
        CGContextStrokeEllipseInRect(cg, CGRectMake(12 - 10, 12 - 10, 20, 20));
    }
    if (tick == 1) path(clock, 3);
    if (tick == 2) path(one, 3);
    if (tick == 3) { path(twoA, 3); path(twoB, 3); }
    if (tick == 4) {
        path(bang, 2);
        CGFloat r = width / unit / 2;
        CGContextFillEllipseInRect(cg, CGRectMake(12 - r, 16 - r, 2 * r, 2 * r));
    }
    CGContextRestoreGState(cg);
}

@implementation FSChatRowView
- (BOOL)isFlipped { return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)isOpaque { return NO; }

// Each label's dot (and the "+N") is a small real view over the row, with the
// label's name as its own toolTip: AppKit shows a view's toolTip when the
// pointer rests on it. A click on one passes up to the row, which opens the
// chat. Their places are known only once the row is drawn, so they follow it.
- (void)syncDotViews {
    CGFloat s = self.owner.scale ?: 1;
    NSMutableArray<FSDotView *> *views = self.dotViews ?: (self.dotViews = [NSMutableArray new]);
    while (views.count > self.dotRects.count) {
        [views.lastObject removeFromSuperview];
        [views removeLastObject];
    }
    while (views.count < self.dotRects.count) {
        FSDotView *v = [FSDotView new];
        [self addSubview:v];
        [views addObject:v];
    }
    for (NSUInteger i = 0; i < views.count; i++) {
        CGRect r = self.dotRects[i].rectValue;
        CGRect f = CGRectMake((r.origin.x - 2) * s, (CGRectGetMidY(r) - 8) * s, (r.size.width + 4) * s, 16 * s);
        if (!NSEqualRects(views[i].frame, f)) views[i].frame = f;
        if (![views[i].toolTip isEqualToString:self.dotTips[i]]) views[i].toolTip = self.dotTips[i];
        [views[i] setAccessibilityElement:NO];
    }
}


// A contact never calls on a row click. Only explicit presses on the
// two controls send an event, including when invoked from VoiceOver.
- (void)callContact:(NSButton *)button {
    if (self.data.kind != 4 || (button != self.voiceButton && button != self.videoButton)) return;
    [self.owner emit:button == self.voiceButton ? 16 : 15 text:self.data.rid a:0 b:0];
}

- (NSButton *)contactButton:(BOOL)video {
    NSButton *button = video ? self.videoButton : self.voiceButton;
    if (!button) {
        NSImage *icon = [[NSImage alloc] initWithData:self.owner.iconData[video ? 9 : 8]];
        icon.template = YES;
        button = [NSButton buttonWithImage:icon target:self action:@selector(callContact:)];
        button.bordered = NO;
        button.imageScaling = NSImageScaleNone;
        // Reused cells are first configured at zero width, before the
        // table assigns their frame. Keep the right inset across resizes.
        button.autoresizingMask = NSViewMinXMargin;
        [self addSubview:button];
    }
    CGFloat s = self.owner.scale ?: 1;
    button.image.size = NSMakeSize(18 * s, 18 * s);
    button.contentTintColor = self.data.buttonInk;
    button.frame = NSMakeRect(NSWidth(self.bounds) - (video ? 44 : 80) * s, (kRowHeight - 32) * s / 2, 32 * s, 32 * s);
    button.toolTip = video ? self.data.buttonTip : self.data.voiceTip;
    [button setAccessibilityLabel:button.toolTip];
    return button;
}

// The trailing button's square, in logical points, or empty when the row has none.
- (CGRect)buttonRect {
    if (!self.data.button) return CGRectZero;
    CGFloat s = self.owner.scale ?: 1, W = NSWidth(self.bounds) / s;
    return CGRectMake(W - kButtonInset - kButtonSide / 2, (kRowHeight - kButtonSide) / 2, kButtonSide, kButtonSide);
}

- (void)syncButtonView {
    CGFloat s = self.owner.scale ?: 1;
    if (!self.data.button) {
        [self.buttonView removeFromSuperview];
        self.buttonView = nil;
        return;
    }
    if (!self.buttonView) {
        FSButtonView *v = [FSButtonView new];
        __weak FSChatRowView *weak = self;
        v.press = ^{ [weak.owner emit:15 text:weak.data.rid a:0 b:0]; };
        [v setAccessibilityElement:YES];
        [v setAccessibilityRole:NSAccessibilityButtonRole];
        [self addSubview:v];
        self.buttonView = v;
    }
    CGRect r = [self buttonRect];
    NSRect f = NSMakeRect(r.origin.x * s, r.origin.y * s, r.size.width * s, r.size.height * s);
    if (!NSEqualRects(self.buttonView.frame, f)) self.buttonView.frame = f;
    self.buttonView.toolTip = self.data.buttonTip;
    [self.buttonView setAccessibilityLabel:self.data.buttonTip];
}

- (BOOL)overButton:(NSEvent *)event {
    if (!self.data.button) return NO;
    CGFloat s = self.owner.scale ?: 1;
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    return CGRectContainsPoint([self buttonRect], CGPointMake(p.x / s, p.y / s));
}

- (void)mouseMoved:(NSEvent *)event {
    BOOL over = [self overButton:event];
    if (over != self.buttonHovered) { self.buttonHovered = over; [self setNeedsDisplay:YES]; }
}

- (void)refresh {
    [self syncButtonView];
    if (self.data.kind == 4) {
        self.voiceButton = [self contactButton:NO];
        self.videoButton = [self contactButton:YES];
    } else if (self.voiceButton) {
        [self.voiceButton removeFromSuperview];
        [self.videoButton removeFromSuperview];
        self.voiceButton = self.videoButton = nil;
    }
    [self setNeedsDisplay:YES];
    self.toolTip = self.data.tooltip.length ? self.data.tooltip : nil;
    [self setAccessibilityElement:self.data.kind != 1];
    [self setAccessibilityRole:self.data.kind == 3 ? NSAccessibilityStaticTextRole : self.data.kind == 4 ? NSAccessibilityGroupRole : NSAccessibilityButtonRole];
    [self setAccessibilityLabel:self.data.access];
    [self setAccessibilitySelected:self.selected];
}

- (void)resetCursorRects {
    if (self.data.kind == 1 || self.data.kind >= 3) return;
    [self addCursorRect:self.bounds cursor:NSCursor.pointingHandCursor];
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *old in self.trackingAreas) [self removeTrackingArea:old];
    [self addTrackingArea:[[NSTrackingArea alloc]
        initWithRect:NSZeroRect
             options:NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveInActiveApp | NSTrackingInVisibleRect
               owner:self userInfo:nil]];
    BOOL inside = self.window && NSPointInRect([self convertPoint:self.window.mouseLocationOutsideOfEventStream
                                                         fromView:nil], self.bounds);
    inside = inside && self.data.kind != 1 && self.data.kind != 3;
    if (inside != self.hovered) { self.hovered = inside; [self setNeedsDisplay:YES]; }
}
- (void)mouseEntered:(NSEvent *)event { self.hovered = self.data.kind != 1 && self.data.kind != 3; [self setNeedsDisplay:YES]; }
- (void)mouseExited:(NSEvent *)event { self.hovered = NO; self.pressed = NO; self.buttonHovered = NO; [self setNeedsDisplay:YES]; }

- (void)mouseDown:(NSEvent *)event {
    if (event.modifierFlags & NSEventModifierFlagControl) { [self rightMouseDown:event]; return; }
    self.pressed = YES;
}
- (void)mouseUp:(NSEvent *)event {
    if (!self.pressed) return;
    self.pressed = NO;
    if (self.data.kind == 1 || self.data.kind >= 3) return;
    if (NSPointInRect([self convertPoint:event.locationInWindow fromView:nil], self.bounds))
        [self.owner emit:[self overButton:event] ? 15 : 1 text:self.data.rid a:0 b:0];
}
- (void)rightMouseDown:(NSEvent *)event {
    if (self.data.kind != 0) return;
    NSPoint p = [self.owner logicalPoint:event];
    [self.owner emit:2 text:self.data.rid a:p.x b:p.y];
}
- (BOOL)accessibilityPerformPress {
    if (self.data.kind == 1 || self.data.kind >= 3) return NO;
    [self.owner emit:1 text:self.data.rid a:0 b:0];
    return YES;
}

- (void)drawIcon:(int)icon in:(CGRect)rect color:(NSColor *)color context:(CGContextRef)cg {
    CGFloat unit = self.owner.scale * self.owner.backing;
    CGImageRef mask = [self.owner maskForIcon:icon pixels:ceil(rect.size.width * unit)];
    if (!mask) return;
    CGContextSaveGState(cg);
    CGContextTranslateCTM(cg, rect.origin.x, rect.origin.y + rect.size.height);
    CGContextScaleCTM(cg, 1, -1);
    CGContextClipToMask(cg, CGRectMake(0, 0, rect.size.width, rect.size.height), mask);
    CGContextSetFillColorWithColor(cg, color.CGColor);
    CGContextFillRect(cg, CGRectMake(0, 0, rect.size.width, rect.size.height));
    CGContextRestoreGState(cg);
}

- (void)drawRect:(NSRect)dirty {
    FSRowData *d = self.data;
    FSListController *o = self.owner;
    if (!d || !o) return;
    FSStyle st = o.style;
    NSColor *accent = col(st.accent), *onAccent = col(st.on_accent), *dim = col(st.dim), *ink = col(st.text);
    CGContextRef cg = NSGraphicsContext.currentContext.CGContext;
    CGFloat s = o.scale;
    CGContextSaveGState(cg);
    CGContextScaleCTM(cg, s, s);
    CGFloat W = NSWidth(self.bounds) / s;
    BOOL selected = self.selected;
    if (d.kind == 1) {
        // A hairline from the text's edge to the list's.
        CGContextSetFillColorWithColor(cg, d.nameInk.CGColor);
        CGContextFillRect(cg, CGRectMake(kTextLeft, kDividerHeight / 2 - 0.5, W - kTextLeft, 1));
        CGContextRestoreGState(cg);
        return;
    }
    CGFloat height = (d.kind == 2 || d.kind == 3) ? kLinkHeight : kRowHeight;

    // The highlight: a card inset from the list's edges.
    if (selected || self.hovered) {
        CGRect card = CGRectMake(8, 2, W - 16, height - 4);
        const uint8_t *fill = selected ? st.selected_fill : st.hover_fill;
        if (st.vibrant) {
            fillPill(cg, card, 10, col(fill));
        } else {
            CGContextSaveGState(cg);
            CGContextSetShadowWithColor(cg, CGSizeMake(0, -2 * s), 6 * s, col(st.shadow).CGColor);
            fillPill(cg, card, 10, col(fill));
            CGContextRestoreGState(cg);
            fillPill(cg, CGRectOffset(card, 0, -1), 10, col(selected ? st.selected_edge : st.hover_edge));
            fillPill(cg, card, 10, col(fill));
        }
    }

    if (d.kind == 4 && [o.table.contact isEqualToString:d.rid]) {
        CGFloat x = W - (o.table.video ? 44 : 80);
        CGContextSetStrokeColorWithColor(cg, NSColor.keyboardFocusIndicatorColor.CGColor);
        CGContextSetLineWidth(cg, 2);
        CGContextStrokeEllipseInRect(cg, CGRectMake(x, (height - 32) / 2, 32, 32));
    }
    if (d.kind == 2 || d.kind == 3) {
        // "View all": the accent's medium line at the text's edge.
        NSFont *lf = font(kLineSize, 1);
        NSAttributedString *t = plain(d.title, kLineSize, 1, d.nameInk);
        CGFloat th = lf.ascender - lf.descender + lf.leading;
        CGFloat inset = d.kind == 3 ? 16 : kTextLeft;
        drawLine(cg, t, inset, (kLinkHeight - th) / 2, lf.ascender, MAX(W - inset - kRightInset, 0), NO);
        CGContextRestoreGState(cg);
        return;
    }

    // The avatar.
    CGRect avatar = CGRectMake(kAvatarCenter - kAvatar / 2, (kRowHeight - kAvatar) / 2, kAvatar, kAvatar);
    NSImage *picture = nil;
    if (d.picture.length) {
        __weak FSListController *weak = o;
        picture = avatarImage(d.picture, ceil(kAvatar * s * o.backing), ^{ [weak avatarLoaded]; });
    }
    if (picture) {
        CGContextSaveGState(cg);
        CGContextAddEllipseInRect(cg, avatar);
        CGContextClip(cg);
        CGContextSetInterpolationQuality(cg, kCGInterpolationHigh);
        [picture drawInRect:avatar fromRect:NSZeroRect operation:NSCompositingOperationSourceOver
                   fraction:1 respectFlipped:YES hints:@{NSImageHintInterpolation : @(NSImageInterpolationHigh)}];
        CGContextRestoreGState(cg);
    } else {
        fillCircle(cg, CGPointMake(CGRectGetMidX(avatar), CGRectGetMidY(avatar)), kAvatar / 2, d.avatarFill);
        if (d.placeholder >= 3) {
            // The Announcements bell, or a call link's chain.
            CGFloat icon = d.placeholder == 3 ? 22 : kAvatar * 0.45;
            [self drawIcon:d.placeholder == 3 ? 11 : 12
                        in:CGRectMake(CGRectGetMidX(avatar) - icon / 2, CGRectGetMidY(avatar) - icon / 2, icon, icon)
                     color:d.placeholder == 3 ? d.ringInk : ink context:cg];
        } else if (d.placeholder == 0) {
            NSFont *f = font(kAvatar * 0.38, 2);
            NSAttributedString *t = plain(d.initials, kAvatar * 0.38, 2, NSColor.whiteColor);
            CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)t);
            double w = CTLineGetTypographicBounds(line, NULL, NULL, NULL);
            CFRelease(line);
            CGFloat lineHeight = f.ascender - f.descender + f.leading;
            drawLine(cg, t, CGRectGetMidX(avatar) - w / 2, CGRectGetMidY(avatar) - lineHeight / 2, f.ascender, 1000, NO);
        } else {
            CGFloat icon = kAvatar * 0.5;
            [self drawIcon:d.placeholder == 1 ? 0 : 1
                        in:CGRectMake(CGRectGetMidX(avatar) - icon / 2, CGRectGetMidY(avatar) - icon / 2, icon, icon)
                     color:NSColor.whiteColor context:cg];
        }
    }
    if (d.extra & FSExtraRing) {
        // Clear of the picture, inside the row's highlight.
        CGContextSetStrokeColorWithColor(cg, d.ringInk.CGColor);
        CGContextSetLineWidth(cg, 2);
        CGContextStrokeEllipseInRect(cg, CGRectInset(avatar, -3, -3));
    }
    if (d.flags & FSRowDisappearing) {
        CGFloat side = MIN(MAX(kAvatar * 0.38, 14), 18);
        CGPoint c = CGPointMake(CGRectGetMaxX(avatar) - side * 0.15, CGRectGetMaxY(avatar) - side * 0.15);
        fillCircle(cg, c, side * 0.58, col(st.surface));
        [self drawIcon:2 in:CGRectMake(c.x - side / 2, c.y - side / 2, side, side) color:accent context:cg];
    }

    if (d.accountName.length) {
        CGPoint c = CGPointMake(CGRectGetMaxX(avatar) - 4, CGRectGetMaxY(avatar) - 4);
        CGRect badge = CGRectMake(c.x - 10, c.y - 10, 20, 20);
        fillCircle(cg, c, 12, col(st.surface));
        __weak FSListController *weak = o;
        NSImage *image = d.accountPicture.length ?
            avatarImage(d.accountPicture, ceil(20 * s * o.backing), ^{ [weak avatarLoaded]; }) : nil;
        if (image) {
            CGContextSaveGState(cg);
            CGContextAddEllipseInRect(cg, badge);
            CGContextClip(cg);
            [image drawInRect:badge fromRect:NSZeroRect operation:NSCompositingOperationSourceOver
                     fraction:1 respectFlipped:YES hints:nil];
            CGContextRestoreGState(cg);
        } else {
            fillCircle(cg, c, 10, d.accountFill);
            [self drawIcon:1 in:CGRectInset(badge, 4, 4) color:NSColor.whiteColor context:cg];
        }
    }
    // The time, the name and its community badge.
    CGFloat left = kTextLeft, right = W - (d.kind == 4 ? 92 : d.button ? kButtonInset + kButtonSide / 2 + 6 : kRightInset), nameTop = kNameTop;
    NSFont *stampFont = font(kStampSize, 0);
    NSAttributedString *stamp = plain(d.stamp, kStampSize, 0, d.stampInk);
    CGFloat stampWidth = drawLine(cg, stamp, 0, 0, 0, 10000, YES);
    drawLine(cg, stamp, right - stampWidth, nameTop + 1, stampFont.ascender, 10000, NO);
    BOOL bold = d.flags & FSRowNameBold;
    int nameWeight = bold ? 2 : (d.extra & FSExtraNameMedium) ? 1 : 0;
    CGFloat nameSize = (d.extra & FSExtraNameLarge) ? 14.5 : kNameSize;
    NSFont *nameFont = font(nameSize, nameWeight);
    CGFloat nameRight = right - stampWidth - 8;
    if (d.flags & FSRowCommunity) {
        CGFloat lineHeight = nameFont.ascender - nameFont.descender + nameFont.leading;
        CGFloat pad = 7, pill = 18, maxText = (nameRight - left) * 0.5 - 2 * pad;
        if (d.community.length && maxText >= 24) {
            NSFont *cf = font(10.5, 1);
            NSAttributedString *t = plain(d.community, 10.5, 1, ink);
            CGFloat tw = MIN(drawLine(cg, t, 0, 0, 0, 10000, YES), maxText);
            CGFloat width = tw + 2 * pad, centerY = nameTop + lineHeight / 2;
            CGRect rect = CGRectMake(nameRight - width, centerY - pill / 2, width, pill);
            NSColor *base = d.communityInk;
            fillPill(cg, rect, pill / 2, [base colorWithAlphaComponent:base.alphaComponent * 0.16]);
            CGPathRef edge = CGPathCreateWithRoundedRect(CGRectInset(rect, 0.5, 0.5), pill / 2 - 0.5, pill / 2 - 0.5, NULL);
            CGContextSetStrokeColorWithColor(cg, [base colorWithAlphaComponent:base.alphaComponent * 0.38].CGColor);
            CGContextSetLineWidth(cg, 1);
            CGContextAddPath(cg, edge);
            CGContextStrokePath(cg);
            CGPathRelease(edge);
            CGFloat textHeight = cf.ascender - cf.descender + cf.leading;
            drawLine(cg, t, rect.origin.x + pad, centerY - textHeight / 2, cf.ascender, maxText, NO);
            nameRight -= width + 6;
        }
    }
    drawLine(cg, plain(d.title, nameSize, nameWeight, d.nameInk), left, nameTop, nameFont.ascender,
             MAX(nameRight - left, 0), NO);

    // The unread count, mention, mute and pin marks, right to left.
    CGFloat lineY = kLineTop, badgeRight = right, markY = lineY + 8;
    if (d.badge == 1) {
        NSFont *bf = font(11, 2);
        NSAttributedString *t = plain(d.badgeText, 11, 2, onAccent);
        CGFloat tw = drawLine(cg, t, 0, 0, 0, 10000, YES);
        CGFloat width = MAX(tw + 12, 20);
        CGPoint c = CGPointMake(badgeRight - 10, markY);
        fillPill(cg, CGRectMake(c.x - width / 2, c.y - 10, width, 20), 10, (d.flags & FSRowBadgeMuted) ? dim : accent);
        CGFloat th = bf.ascender - bf.descender + bf.leading;
        drawLine(cg, t, c.x - tw / 2, c.y - th / 2, bf.ascender, 10000, NO);
        badgeRight -= width + 6;
    } else if (d.badge == 2) {
        fillCircle(cg, CGPointMake(badgeRight - 10, markY), 5, (d.flags & FSRowBadgeMuted) ? dim : accent);
        badgeRight -= 16;
    }
    if ((d.extra & FSExtraChevron) && !d.badge) {
        [self drawIcon:10 in:CGRectMake(badgeRight - 14, markY - 7, 14, 14) color:dim context:cg];
        badgeRight -= 20;
    }
    if (d.flags & FSRowMention) {
        NSFont *mf = font(12, 2);
        NSAttributedString *t = plain(@"@", 12, 2, onAccent);
        CGFloat tw = drawLine(cg, t, 0, 0, 0, 10000, YES);
        CGPoint c = CGPointMake(badgeRight - 10, markY);
        fillCircle(cg, c, 10, accent);
        CGFloat th = mf.ascender - mf.descender + mf.leading;
        drawLine(cg, t, c.x - tw / 2, c.y - th / 2, mf.ascender, 10000, NO);
        badgeRight -= 26;
    }
    if (d.flags & FSRowMuted) {
        [self drawIcon:3 in:CGRectMake(badgeRight - 8 - 7.5, markY - 7.5, 15, 15) color:dim context:cg];
        badgeRight -= 20;
    }
    if (d.flags & FSRowPinned) {
        [self drawIcon:4 in:CGRectMake(badgeRight - 8 - 7, markY - 7, 14, 14) color:dim context:cg];
        badgeRight -= 20;
    }

    // The labels the chat wears: up to three colour dots, then "+N", beside
    // the marks and before the preview, which gives up the room.
    self.dotRects = [NSMutableArray new];
    self.dotTips = [NSMutableArray new];
    NSUInteger shown = MIN(d.dotColors.count, 3), more = d.dotColors.count - shown;
    if (shown) {
        const CGFloat kDot = 8, kDotGap = 4;
        NSAttributedString *moreText = more ? plain([NSString stringWithFormat:@"+%lu", (unsigned long)more], 10.5, 1, dim) : nil;
        CGFloat moreWidth = moreText ? drawLine(cg, moreText, 0, 0, 0, 10000, YES) : 0;
        CGFloat width = shown * kDot + (shown - 1) * kDotGap + (more ? kDotGap + moreWidth : 0);
        CGFloat dx = badgeRight - width;
        for (NSUInteger i = 0; i < shown; i++) {
            CGRect rect = CGRectMake(dx, markY - kDot / 2, kDot, kDot);
            fillCircle(cg, CGPointMake(CGRectGetMidX(rect), CGRectGetMidY(rect)), kDot / 2, d.dotColors[i]);
            [self.dotRects addObject:[NSValue valueWithRect:rect]];
            [self.dotTips addObject:d.dotNames[i]];
            dx += kDot + kDotGap;
        }
        if (more) {
            NSFont *mf = font(10.5, 1);
            CGFloat th = mf.ascender - mf.descender + mf.leading;
            drawLine(cg, moreText, dx, markY - th / 2, mf.ascender, 10000, NO);
            NSArray *rest = [d.dotNames subarrayWithRange:NSMakeRange(shown, more)];
            [self.dotRects addObject:[NSValue valueWithRect:CGRectMake(dx, markY - 8, moreWidth, 16)]];
            [self.dotTips addObject:[rest componentsJoinedByString:@", "]];
        }
        badgeRight -= width + 8;
    }
    NSString *tipSig = [NSString stringWithFormat:@"%@|%@|%.1f", self.dotRects, self.dotTips, s];
    if (![tipSig isEqualToString:self.tipSignature]) {
        self.tipSignature = tipSig;
        __weak FSChatRowView *weak = self;
        dispatch_async(dispatch_get_main_queue(), ^{ [weak syncDotViews]; });
    }

    // The preview line, after the delivery marks.
    CGFloat x = left;
    if (d.flags & FSRowTickSlot) {
        if (d.tick) strokeTicks(cg, CGRectMake(x, lineY, 16, 16), d.tick, d.tickInk);
        x += 20;
    }
    if (d.glyph) {
        [self drawIcon:d.glyph - 1 in:CGRectMake(x, lineY + 1, 15, 15) color:d.glyphInk context:cg];
        x += 21;
    }
    NSFont *lf = font(kLineSize, 0);
    CGFloat avail = MAX(badgeRight - x, 0);
    if (d.tail.length) {
        // The kind of call gives way; how long it was stays whole.
        NSAttributedString *tail = plain(d.tail, kLineSize, 0, d.tailInk);
        CGFloat tw = drawLine(cg, tail, 0, 0, 0, 100000, YES), sp = drawLine(cg, plain(@" ", kLineSize, 0, dim), 0, 0, 0, 100000, YES);
        CGFloat hw = drawLine(cg, d.preview, 0, 0, 0, 100000, YES);
        CGFloat dots = drawLine(cg, plain(@"…", kLineSize, 0, dim), 0, 0, 0, 100000, YES);
        if (hw + sp + tw > avail && tw + sp + dots <= avail) {
            CGFloat shown = drawLine(cg, d.preview, x, lineY, lf.ascender, avail - tw - sp, NO);
            drawLine(cg, tail, x + shown + sp, lineY, lf.ascender, tw, NO);
        } else {
            NSMutableAttributedString *all = [d.preview mutableCopy];
            [all appendAttributedString:plain(@" ", kLineSize, 0, dim)];
            [all appendAttributedString:tail];
            drawLine(cg, all, x, lineY, lf.ascender, avail, NO);
        }
    } else {
        drawLine(cg, d.preview, x, lineY, lf.ascender, avail, NO);
    }
    if (d.button) {
        CGRect b = [self buttonRect];
        [self drawIcon:d.button - 1 in:CGRectMake(CGRectGetMidX(b) - 9, CGRectGetMidY(b) - 9, 18, 18)
                 color:self.buttonHovered ? d.buttonHoverInk : d.buttonInk context:cg];
    }
    CGContextRestoreGState(cg);
}
@end

@implementation FSChatTable
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)becomeFirstResponder {
    if (!self.programmatic) [self.owner emit:11 text:nil a:0 b:0];
    return [super becomeFirstResponder];
}
- (BOOL)resignFirstResponder {
    if (self.contact) {
        self.contact = nil;
        [self setNeedsDisplay:YES];
    }
    if (!self.programmatic) [self.owner emit:12 text:nil a:0 b:0];
    return [super resignFirstResponder];
}
- (void)drawFocusRingMask {}
- (NSRect)focusRingMaskBounds { return NSZeroRect; }

- (void)keyDown:(NSEvent *)event {
    NSEventModifierFlags mods = event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask;
    NSString *plainKeys = event.charactersIgnoringModifiers;
    unichar key = plainKeys.length ? [plainKeys characterAtIndex:0] : 0;
    BOOL command = mods & (NSEventModifierFlagCommand | NSEventModifierFlagControl);
    BOOL option = mods & NSEventModifierFlagOption, shift = mods & NSEventModifierFlagShift;
    BOOL navigation = key == NSUpArrowFunctionKey || key == NSDownArrowFunctionKey || key == NSHomeFunctionKey ||
                      key == NSEndFunctionKey || key == NSPageUpFunctionKey || key == NSPageDownFunctionKey;
    // Shortcuts, and the arrows with Option or Shift, belong to the window.
    if (command || ((option || shift) && navigation)) { [self.nextResponder keyDown:event]; return; }
    FSListController *o = self.owner;
    // The picker has one Tab stop. Arrows move between contacts and
    // their two buttons. Return alone, without a target, cannot call.
    if (o.rows.firstObject.kind == 3 && o.rows.lastObject.kind == 4 && !option && !shift &&
        (navigation || key == NSLeftArrowFunctionKey || key == NSRightArrowFunctionKey ||
         key == '\r' || key == 3 || key == ' ')) {
        NSInteger at = -1;
        for (NSInteger i = 0; i < (NSInteger)o.rows.count; i++) {
            FSRowData *d = o.rows[i];
            if (d.kind == 4 && [self.contact isEqualToString:d.rid]) { at = i; break; }
        }
        if (key == '\r' || key == 3 || key == ' ') {
            if (at >= 0 && !event.isARepeat && NSIntersectsRect([self rectOfRow:at], self.visibleRect))
                [o emit:self.video ? 15 : 16 text:self.contact a:0 b:0];
            return;
        }
        BOOL back = key == NSUpArrowFunctionKey || key == NSPageUpFunctionKey || key == NSEndFunctionKey;
        NSInteger step = back ? -1 : 1;
        NSInteger last = (NSInteger)o.rows.count - 1;
        NSInteger next = at;
        if (at < 0 || key == NSHomeFunctionKey || key == NSEndFunctionKey) {
            next = back ? last : 0;
            self.video = NO;
        } else if (navigation) {
            NSInteger page = [self rowsInRect:self.visibleRect].length;
            next += step * ((key == NSPageUpFunctionKey || key == NSPageDownFunctionKey) ? MAX(1, page - 1) : 1);
            next = MAX(0, MIN(last, next));
        }
        while (next >= 0 && next <= last && o.rows[next].kind != 4) next += step;
        if (next < 0 || next > last) return;
        if (key == NSLeftArrowFunctionKey || key == NSRightArrowFunctionKey) self.video = key == NSRightArrowFunctionKey;
        self.contact = o.rows[next].rid;
        [self scrollRowToVisible:next];
        [self setNeedsDisplay:YES];
        return;
    }
    if (key == NSUpArrowFunctionKey) [o emit:3 text:nil a:-1 b:0];
    else if (key == NSDownArrowFunctionKey) [o emit:3 text:nil a:1 b:0];
    else if (key == NSHomeFunctionKey) [o emit:4 text:nil a:0 b:0];
    else if (key == NSEndFunctionKey) [o emit:5 text:nil a:0 b:0];
    else if (key == NSPageUpFunctionKey) [o emit:6 text:nil a:-1 b:0];
    else if (key == NSPageDownFunctionKey) [o emit:6 text:nil a:1 b:0];
    else if (key == '\r' || key == 3) [o emit:7 text:nil a:0 b:0];
    else if (key == 0x1b) [o emit:14 text:nil a:0 b:0];
    else if (key == 0x19 || (key == '\t' && shift)) [self.window selectPreviousKeyView:self];
    else if (key == '\t') [self.window selectNextKeyView:self];
    else if (key == ' ') [o emit:7 text:nil a:0 b:0];
    else {
        NSString *typed = event.characters;
        unichar first = typed.length ? [typed characterAtIndex:0] : 0;
        BOOL function = first >= 0xF700 && first <= 0xF8FF;
        if (typed.length && first >= 0x20 && first != 0x7f && !function) [o emit:8 text:typed a:0 b:0];
        else [self.nextResponder keyDown:event];
    }
}
// Scrolling is the system's own; the arrows are Rust's.
- (void)moveUp:(id)sender {}
- (void)moveDown:(id)sender {}
@end

@implementation FSListController
- (void)emit:(int)kind text:(NSString *)text a:(double)a b:(double)b {
    if (!self.notify) return;
    const char *bytes = text.UTF8String;
    self.notify(kind, (const uint8_t *)bytes, bytes ? strlen(bytes) : 0, a, b);
}

- (NSPoint)logicalPoint:(NSEvent *)event {
    NSView *host = self.host;
    NSPoint p = [host convertPoint:event.locationInWindow fromView:nil];
    if (!host.isFlipped) p.y = NSHeight(host.bounds) - p.y;
    return NSMakePoint(p.x / self.scale, p.y / self.scale);
}

- (CGImageRef)maskForIcon:(int)icon pixels:(CGFloat)pixels {
    NSString *key = [NSString stringWithFormat:@"%d@%d", icon, (int)pixels];
    id hit = self.masks[key];
    if (hit) return hit == NSNull.null ? NULL : (__bridge CGImageRef)hit;
    CGImageRef mask = NULL;
    if (icon < (int)self.iconData.count) {
        NSImage *image = [[NSImage alloc] initWithData:self.iconData[icon]];
        if (image.isValid) {
            NSRect rect = NSMakeRect(0, 0, pixels, pixels);
            mask = [image CGImageForProposedRect:&rect context:nil hints:nil];
        }
    }
    self.masks[key] = mask ? (__bridge id)mask : NSNull.null;
    return mask;
}

- (void)avatarLoaded {
    [self.table enumerateAvailableRowViewsUsingBlock:^(NSTableRowView *rowView, __unused NSInteger row) {
        FSChatRowView *cell = [rowView viewAtColumn:0];
        [cell setNeedsDisplay:YES];
    }];
}

- (NSInteger)numberOfRowsInTableView:(NSTableView *)tableView { return self.total; }
- (CGFloat)tableView:(NSTableView *)tableView heightOfRow:(NSInteger)row {
    NSUInteger position = (NSUInteger)row + 1;
    if (position == self.chatsHeading || position == self.messagesHeading || position == self.contactsHeading) {
        return kLinkHeight * self.scale;
    }
    FSRowData *d = [self dataAtRow:row];
    return (d.kind == 1 ? kDividerHeight : (d.kind == 2 || d.kind == 3) ? kLinkHeight : kRowHeight) * self.scale;
}
- (BOOL)tableView:(NSTableView *)tableView shouldSelectRow:(NSInteger)row { return NO; }

- (FSRowData *)dataAtRow:(NSInteger)row {
    NSInteger index = row - self.rowStart;
    return index >= 0 && index < (NSInteger)self.rows.count ? self.rows[index] : nil;
}

- (void)configure:(FSChatRowView *)view row:(NSInteger)row {
    view.owner = self;
    view.data = [self dataAtRow:row];
    view.selected = view.data && [view.data.rid isEqualToString:self.selected];
    [view refresh];
}

- (NSView *)tableView:(NSTableView *)tableView viewForTableColumn:(NSTableColumn *)column row:(NSInteger)row {
    FSChatRowView *view = [tableView makeViewWithIdentifier:@"row" owner:self];
    if (!view) {
        view = [[FSChatRowView alloc] initWithFrame:NSZeroRect];
        view.identifier = @"row";
    }
    [self configure:view row:row];
    return view;
}

- (void)reconfigureVisible {
    [self.table enumerateAvailableRowViewsUsingBlock:^(NSTableRowView *rowView, NSInteger row) {
        [self configure:[rowView viewAtColumn:0] row:row];
    }];
}

- (void)visibleFirst:(NSInteger *)first count:(NSInteger *)count {
    NSRect visible = self.scroll.contentView.bounds;
    NSRange range = [self.table rowsInRect:visible];
    *first = range.location == NSNotFound ? 0 : (NSInteger)range.location;
    *count = (NSInteger)range.length;
}

- (void)scrolled:(NSNotification *)note {
    NSInteger first, count;
    [self visibleFirst:&first count:&count];
    NSInteger end = self.rowStart + (NSInteger)self.rows.count;
    BOOL before = first < self.rowStart + 4 && self.rowStart > 0;
    BOOL after = first + count > end - 4 && end < self.total;
    if ((before || after) && (first != self.lastFirst || count != self.lastCount)) {
        self.lastFirst = first;
        self.lastCount = count;
        [self emit:13 text:nil a:first b:count];
    }
}
@end

// ---------------------------------------------------------------------------
// The entry points

static char listKey;

static FSListController *controllerFor(NSView *host, BOOL make, FSListEvent notify) {
    FSListController *c = objc_getAssociatedObject(host, &listKey);
    if (c || !make) return c;
    c = [FSListController new];
    c.host = host;
    c.notify = notify;
    c.masks = [NSMutableDictionary new];
    c.rows = @[];
    c.scale = 1;
    c.backing = 2;
    FSChatTable *table = [[FSChatTable alloc] initWithFrame:NSZeroRect];
    table.owner = c;
    table.headerView = nil;
    table.intercellSpacing = NSZeroSize;
    table.backgroundColor = NSColor.clearColor;
    table.selectionHighlightStyle = NSTableViewSelectionHighlightStyleNone;
    table.focusRingType = NSFocusRingTypeNone;
    table.style = NSTableViewStylePlain;
    table.gridStyleMask = NSTableViewGridNone;
    table.allowsColumnResizing = NO;
    table.allowsColumnReordering = NO;
    table.columnAutoresizingStyle = NSTableViewLastColumnOnlyAutoresizingStyle;
    NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:@"chat"];
    column.resizingMask = NSTableColumnAutoresizingMask;
    [table addTableColumn:column];
    table.dataSource = c;
    table.delegate = c;
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSZeroRect];
    scroll.drawsBackground = NO;
    scroll.borderType = NSNoBorder;
    scroll.hasVerticalScroller = YES;
    scroll.hasHorizontalScroller = NO;
    scroll.autohidesScrollers = YES;
    scroll.scrollerStyle = NSScrollerStyleOverlay;
    scroll.automaticallyAdjustsContentInsets = NO;
    scroll.documentView = table;
    scroll.contentView.postsBoundsChangedNotifications = YES;
    [[NSNotificationCenter defaultCenter] addObserver:c selector:@selector(scrolled:)
                                                 name:NSViewBoundsDidChangeNotification
                                               object:scroll.contentView];
    [scroll setAccessibilityElement:YES];
    c.scroll = scroll;
    c.table = table;
    [host addSubview:scroll];
    objc_setAssociatedObject(host, &listKey, c, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    activeController = c;
    return c;
}

static NSString *const kGlide = @"glide";

// Where each row on screen is drawn now, part way through a glide included.
static NSDictionary<NSString *, NSNumber *> *rowPlaces(FSListController *c) {
    NSMutableDictionary *places = [NSMutableDictionary new];
    [c.table enumerateAvailableRowViewsUsingBlock:^(NSTableRowView *rowView, NSInteger row) {
        FSChatRowView *view = [rowView viewAtColumn:0];
        if (!view.data || view.data.kind != 0) return;
        CGFloat y = NSMinY([c.table rectOfRow:row]);
        if ([rowView.layer animationForKey:kGlide]) y += rowView.layer.presentationLayer.transform.m42;
        places[view.data.rid] = @(y);
    }];
    return places;
}

// A chat that changed place: its neighbours glide to theirs and it settles into
// its own. Another filter, account or search is a different list, and jumps.
static void glideRows(FSListController *c, NSDictionary<NSString *, NSNumber *> *before) {
    if (!before.count || NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion) return;
    NSRange shown = [c.table rowsInRect:c.scroll.contentView.bounds];
    NSMutableArray<FSChatRowView *> *views = [NSMutableArray new];
    NSMutableArray<NSNumber *> *moves = [NSMutableArray new];
    NSInteger entered = 0, mover = -1;
    CGFloat most = 0.5;
    for (NSUInteger row = shown.location; row < NSMaxRange(shown); row++) {
        FSChatRowView *view = [c.table viewAtColumn:0 row:(NSInteger)row makeIfNecessary:YES];
        view.superview.wantsLayer = YES;
        if (!view.data || view.data.kind != 0 || !view.superview.layer) return;
        NSNumber *old = before[view.data.rid];
        CGFloat move = old ? old.doubleValue - NSMinY([c.table rectOfRow:(NSInteger)row]) : NAN;
        if (!old) {
            entered++;
        } else if (fabs(move) > most + 0.5 || (fabs(move) > most - 0.5 && move > 0)) {
            most = fabs(move);
            mover = (NSInteger)views.count;
        }
        [views addObject:view];
        [moves addObject:@(move)];
    }
    if (entered > 1 || (!entered && mover < 0)) return;
    if (entered) mover = -1;
    CGFloat last = -CGFLOAT_MAX;
    for (NSUInteger i = 0; i < views.count; i++) {
        CGFloat move = moves[i].doubleValue;
        if ((NSInteger)i == mover || isnan(move)) continue;
        CGFloat old = move + NSMinY([c.table rectOfRow:(NSInteger)(shown.location + i)]);
        if (old <= last) return;
        last = old;
    }
    for (NSUInteger i = 0; i < views.count; i++) {
        // The table's own row: the view inside it is clipped to its edges.
        CALayer *layer = views[i].superview.layer;
        CGFloat move = moves[i].doubleValue;
        BOOL settles = (NSInteger)i == mover || isnan(move);
        [layer removeAnimationForKey:kGlide];
        if (!settles && fabs(move) < 0.5) continue;
        // Rows are clear: one crossing the others would print over their text.
        if (settles) move = (isnan(move) || move > 0 ? 0.35 : -0.35) * kRowHeight * c.scale;
        CABasicAnimation *slide = [CABasicAnimation animationWithKeyPath:@"transform.translation.y"];
        slide.fromValue = @(move);
        slide.toValue = @0;
        CAAnimationGroup *group = [CAAnimationGroup animation];
        group.animations = @[slide];
        if (settles) {
            CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
            fade.fromValue = @0;
            fade.toValue = @1;
            group.animations = @[slide, fade];
        }
        group.duration = 0.28;
        group.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.2 :0 :0 :1];
        [layer addAnimation:group forKey:kGlide];
    }
}

static void report(FSListController *c, FSListState *out) {
    if (!out) return;
    NSInteger first, count;
    [c visibleFirst:&first count:&count];
    out->exists = 1;
    out->offset = c.scroll.contentView.bounds.origin.y / c.scale;
    out->first = first;
    out->count = count;
    out->responder = c.scroll.window.firstResponder == c.table;
}

// Hides the list (the frame is NULL), or lays it out and updates what changed.
bool fs_chat_list(void *view, const FSListFrame *f, FSListState *out, FSListEvent notify) {
    NSView *host = (__bridge NSView *)view;
    NSWindow *window = host.window;
    FSListController *c = controllerFor(host, f && window, notify);
    if (out) memset(out, 0, sizeof *out);
    if (!c) return false;
    c.notify = notify;
    if (!f || !window) {
        if (c.scroll.window.firstResponder == c.table) {
            c.table.programmatic = YES;
            [window makeFirstResponder:host];
            c.table.programmatic = NO;
        }
        c.table.contact = nil;
        c.scroll.hidden = YES;
        report(c, out);
        return true;
    }
    CGFloat backing = window.backingScaleFactor, scale = f->ppp / backing;
    BOOL rescaled = fabs(scale - c.scale) > 1e-6 || fabs(backing - c.backing) > 1e-6;
    c.scale = scale;
    c.backing = backing;
    c.style = f->style;
    if (c.iconData.count == 0 || f->icons[0].ptr) {
        NSMutableArray *icons = [NSMutableArray new];
        for (int i = 0; i < FSIconCount; i++)
            [icons addObject:[NSData dataWithBytes:f->icons[i].ptr length:f->icons[i].len]];
        if (![icons isEqualToArray:c.iconData]) { c.iconData = icons; [c.masks removeAllObjects]; }
    }
    NSRect rect = NSMakeRect(f->x * scale, f->y * scale, f->w * scale, f->h * scale);
    if (!host.isFlipped) rect.origin.y = NSHeight(host.bounds) - NSMaxY(rect);
    c.scroll.hidden = f->hidden;
    if (!NSEqualRects(c.scroll.frame, rect)) c.scroll.frame = rect;
    NSString *label = str(f->label);
    if (![[c.scroll accessibilityLabel] isEqualToString:label]) [c.scroll setAccessibilityLabel:label];
    NSTableColumn *column = c.table.tableColumns.firstObject;
    CGFloat width = c.scroll.contentSize.width;
    if (column.width != width) column.width = width;
    if (c.table.rowHeight != kRowHeight * scale) c.table.rowHeight = kRowHeight * scale;

    c.selected = str(f->selected);
    NSDictionary *before = nil;
    if (f->rows && !f->hidden && !f->set_offset && !rescaled && window.isVisible &&
        labs(c.total - (NSInteger)f->total) <= 1)
        before = rowPlaces(c);
    BOOL reload = rescaled, counted = c.total != (NSInteger)f->total;
    if (f->rows) {
        NSMutableArray *rows = [NSMutableArray arrayWithCapacity:f->row_count];
        NSUInteger signature = 0;
        BOOL mixed = NO, keepsContact = NO;
        for (size_t i = 0; i < f->row_count; i++) {
            FSRowData *row = makeRow(&f->rows[i]);
            [rows addObject:row];
            if (row.kind == 4 && [c.table.contact isEqualToString:row.rid]) keepsContact = YES;
            mixed |= f->rows[i].kind != 0;
        }
        if (c.chatsHeading != f->headings[0] || c.messagesHeading != f->headings[1] ||
            c.contactsHeading != f->headings[2]) {
            c.chatsHeading = f->headings[0];
            c.messagesHeading = f->headings[1];
            c.contactsHeading = f->headings[2];
            reload = YES;
        }
        if (mixed && !c.chatsHeading && !c.messagesHeading && !c.contactsHeading)
            for (size_t i = 0; i < f->row_count; i++) signature = signature * 31 + f->rows[i].kind + 1;
        // Rows of other heights (dividers, links) need the table laid out again.
        if (signature != c.kindSignature) { c.kindSignature = signature; reload = YES; }
        if (!keepsContact) c.table.contact = nil;
        c.rows = rows;
        c.rowStart = (NSInteger)f->row_start;
    }
    c.total = (NSInteger)f->total;
    if (counted && !reload) {
        // Chat rows share one height, so the ones on screen can stay.
        if (before && !c.kindSignature && !c.chatsHeading && !c.messagesHeading && !c.contactsHeading) {
            [c.table noteNumberOfRowsChanged];
            [c.table layoutSubtreeIfNeeded];
        } else {
            reload = YES;
        }
    }
    if (reload) [c.table reloadData];
    else [c reconfigureVisible];
    if (before) glideRows(c, before);
    if (f->set_offset) {
        NSClipView *clip = c.scroll.contentView;
        CGFloat maxOffset = MAX(0, NSHeight(c.table.frame) - NSHeight(clip.bounds));
        [clip scrollToPoint:NSMakePoint(0, MIN(MAX(f->offset * scale, 0), maxOffset))];
        [c.scroll reflectScrolledClipView:clip];
    }
    BOOL responder = window.firstResponder == c.table;
    BOOL focus = f->focus && !f->hidden;
    if (focus && !responder && window.isKeyWindow) {
        c.table.programmatic = YES;
        [window makeFirstResponder:c.table];
        c.table.programmatic = NO;
    } else if (!focus && responder) {
        c.table.programmatic = YES;
        [window makeFirstResponder:host];
        c.table.programmatic = NO;
    }
    report(c, out);
    return true;
}

void fs_chat_list_remove(void *view) {
    NSView *host = (__bridge NSView *)view;
    FSListController *c = objc_getAssociatedObject(host, &listKey);
    if (!c) return;
    [[NSNotificationCenter defaultCenter] removeObserver:c];
    c.notify = NULL;
    [c.scroll removeFromSuperview];
    objc_setAssociatedObject(host, &listKey, nil, OBJC_ASSOCIATION_ASSIGN);
}

// The list as drawn, premultiplied RGBA at the window's pixel scale, for the
// demo's screenshots. Returns the pixel size and origin in the host's top-left
// space, or false when there is nothing to draw.
bool fs_chat_list_snapshot(void *view, uint8_t **rgba, int32_t *w, int32_t *h, int32_t *x, int32_t *y) {
    NSView *host = (__bridge NSView *)view;
    FSListController *c = objc_getAssociatedObject(host, &listKey);
    if (!c || c.scroll.hidden || !host.window) return false;
    CGFloat backing = host.window.backingScaleFactor;
    NSRect bounds = c.scroll.bounds;
    NSBitmapImageRep *rep = [c.scroll bitmapImageRepForCachingDisplayInRect:bounds];
    [c.scroll cacheDisplayInRect:bounds toBitmapImageRep:rep];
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
    NSRect frame = c.scroll.frame;
    CGFloat top = host.isFlipped ? NSMinY(frame) : NSHeight(host.bounds) - NSMaxY(frame);
    *rgba = out;
    *w = width;
    *h = height;
    *x = (int32_t)lrint(NSMinX(frame) * backing);
    *y = (int32_t)lrint(top * backing);
    return true;
}

void fs_chat_list_free(uint8_t *rgba) { free(rgba); }
