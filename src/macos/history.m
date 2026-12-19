// SPIKE: the message history as one AppKit text view. See history.rs.
//
// One NSTextView (TextKit 1, non-contiguous layout) holds the whole history
// as attributed text inside an NSScrollView: every message is a paragraph,
// its bubble is painted behind the lines by the view, and the day separators
// are centred paragraphs. A single text storage gives selection and copying
// across rows for free, and the layout manager lays out only what is near the
// viewport. The paragraph indents shrink-wrap each bubble: Rust hands over
// plain items, the width is measured here with TextKit.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <CoreImage/CoreImage.h>
#import <Accelerate/Accelerate.h>
#import <objc/runtime.h>
#include <stdint.h>
#include <string.h>
#include <dlfcn.h>

typedef struct { const uint8_t *ptr; size_t len; } FSHStr;
typedef struct { FSHStr text; int64_t ts; uint8_t from_me; } FSHItem;
typedef struct {
    uint8_t shown;
    double glass[4], avatar[4], radius;
    FSHStr title, subtitle, picture, initials;
    uint8_t fill[4], text[4], sub[4], on_avatar[4];
    uint8_t badge;
    uint8_t dots[3][4];
    size_t dot_count;
} FSHChip;
typedef struct { uint8_t shown; double rect[4], ease; uint8_t veil[4]; } FSHBand;
typedef struct { uint8_t shown; double row[4], close[4], keys[4]; FSHStr text; uint8_t color[4]; } FSHHint;
typedef struct { FSHStr text; uint8_t error; } FSHToast;
typedef struct {
    double x, y, w, h, ppp, inset_top, inset_bottom;
    uint8_t hidden, reset;
    FSHChip chip;
    FSHBand band, bottom_band;
    FSHHint hint;
    const FSHToast *toasts; size_t toast_count; double toast_bottom;
    const FSHItem *append; size_t append_count;
    const FSHItem *prepend; size_t prepend_count;
    uint8_t background[4], bubble_in[4], bubble_out[4], text[4], dim[4], pill[4], pill_text[4];
} FSHFrame;
typedef struct {
    double offset, max_offset;
    int64_t messages;
    uint8_t at_bottom, exists;
} FSHState;
typedef void (*FSHNotify)(int32_t kind, int64_t value);

enum { kMessageIn = 1, kMessageOut = 2, kSeparator = 3 };
static NSString *const kKind = @"FSHKind";
static const CGFloat kMargin = 12, kPadH = 12, kPadV = 6, kRadius = 16;

static NSColor *color(const uint8_t c[4]) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:c[3] / 255.0];
}
static NSString *str(FSHStr s) {
    if (!s.ptr) return @"";
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}
static void hlog(NSString *line) { fprintf(stderr, "history-spike: %s\n", line.UTF8String); }

@class FSHController;
static void frostRefresh(FSHController *c);

@interface FSHText : NSTextView
@property(weak) FSHController *owner;
@property NSTrackingArea *tracking;
@end

@interface FSHController : NSObject
@property(weak) NSView *host;
@property NSScrollView *scroll;
@property FSHText *text;
@property NSTextStorage *storage;
@property NSLayoutManager *layout;
@property FSHNotify notify;
@property CGFloat width;
@property BOOL atBottom, programmatic, askedOlder, built, test;
@property NSInteger lastDay, firstDay, messages;
@property NSColor *bubbleIn, *bubbleOut, *pill, *textColor, *dimColor, *pillText;
@property NSFont *bodyFont, *timeFont, *separatorFont;
@property NSMutableDictionary<NSNumber *, NSParagraphStyle *> *styles;
@property NSCalendar *calendar;
@property NSDateFormatter *timeFormat, *dayFormat;
- (void)hoverAt:(NSPoint)point;
- (void)scheduleFrost;
@property BOOL frostScheduled, topShown, bottomShown;
@property NSInteger contentVersion;
@property(copy) NSString *maskSignature;
@property NSMutableArray *frostKeys, *frostReps, *frostRects, *frostOffsets;
@property double frostTotal, frostMax;
@property NSInteger frostCount;
@property NSRect topTL, bottomTL;
@property NSPoint scrollTL;
@property(strong) NSArray *topStrengths, *topLocations, *bottomStrengths, *bottomLocations;
@property double lastDrift, lastHeight;
@property(copy) NSString *toastSignature;
@property NSView *hintView, *toastView, *bandView, *bottomBandView;
@property NSVisualEffectView *bandFrost;
@property CAGradientLayer *bandVeil;
@property(copy) NSString *bandSignature;
@property NSTextField *hintLabel;
@property NSButton *hintClose, *hintKeys;
@property NSView *badgeView;
@property NSMutableArray<NSView *> *dotViews;
@property NSGlassEffectContainerView *hoverBar API_AVAILABLE(macos(26.0));
@property NSUInteger hoverStart;
@property NSView *chipLayer;
@property NSGlassEffectView *chipGlass API_AVAILABLE(macos(26.0));
@property NSTextField *chipName, *chipSub, *avatarLabel;
@property NSImageView *avatarImage;
@property NSView *avatarView;
@property BOOL chipLogged;
@property(copy) NSString *picturePath;
@end

@implementation FSHText
- (BOOL)isOpaque { return NO; }
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (self.tracking) [self removeTrackingArea:self.tracking];
    self.tracking = [[NSTrackingArea alloc] initWithRect:self.bounds
                                                 options:NSTrackingMouseMoved | NSTrackingMouseEnteredAndExited | NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect
                                                   owner:self userInfo:nil];
    [self addTrackingArea:self.tracking];
}
- (void)mouseMoved:(NSEvent *)event {
    [super mouseMoved:event];
    [self.owner hoverAt:[self convertPoint:event.locationInWindow fromView:nil]];
}
- (void)mouseExited:(NSEvent *)event {
    [super mouseExited:event];
    [self.owner hoverAt:NSMakePoint(-1e6, -1e6)];
}
- (void)drawRect:(NSRect)dirty {
    FSHController *c = self.owner;
    NSLayoutManager *lm = self.layoutManager;
    NSTextContainer *tc = self.textContainer;
    NSPoint origin = self.textContainerOrigin;
    NSRect local = NSOffsetRect(dirty, -origin.x, -origin.y);
    NSRange glyphs = [lm glyphRangeForBoundingRect:NSInsetRect(local, 0, -40) inTextContainer:tc];
    NSRange chars = [lm characterRangeForGlyphRange:glyphs actualGlyphRange:NULL];
    NSString *string = self.textStorage.string;
    NSUInteger at = chars.location, end = NSMaxRange(chars);
    while (at < end && at < string.length) {
        NSUInteger start, next, contents;
        [string getParagraphStart:&start end:&next contentsEnd:&contents forRange:NSMakeRange(at, 0)];
        at = MAX(next, at + 1);
        NSNumber *kind = [self.textStorage attribute:kKind atIndex:start effectiveRange:NULL];
        if (!kind || contents <= start) continue;
        NSRange paragraph = [lm glyphRangeForCharacterRange:NSMakeRange(start, contents - start) actualCharacterRange:NULL];
        __block NSRect used = NSZeroRect;
        __block BOOL any = NO;
        [lm enumerateLineFragmentsForGlyphRange:paragraph
                                     usingBlock:^(NSRect rect __unused, NSRect usedRect, NSTextContainer *t __unused, NSRange r __unused, BOOL *stop __unused) {
            used = any ? NSUnionRect(used, usedRect) : usedRect;
            any = YES;
        }];
        if (!any) continue;
        used = NSOffsetRect(used, origin.x, origin.y);
        BOOL separator = kind.intValue == kSeparator;
        NSRect bubble = NSInsetRect(used, separator ? -10 : -kPadH, separator ? -3 : -kPadV);
        if (!NSIntersectsRect(bubble, dirty)) continue;
        [(kind.intValue == kMessageIn ? c.bubbleIn : kind.intValue == kMessageOut ? c.bubbleOut : c.pill) setFill];
        CGFloat radius = separator ? NSHeight(bubble) / 2 : kRadius;
        [[NSBezierPath bezierPathWithRoundedRect:bubble xRadius:radius yRadius:radius] fill];
    }
    [super drawRect:dirty];
}
@end

@implementation FSHController

- (instancetype)init {
    if ((self = [super init])) {
        _styles = [NSMutableDictionary new];
        _calendar = NSCalendar.currentCalendar;
        _timeFormat = [NSDateFormatter new];
        _timeFormat.timeStyle = NSDateFormatterShortStyle;
        _timeFormat.dateStyle = NSDateFormatterNoStyle;
        _dayFormat = [NSDateFormatter new];
        _dayFormat.dateStyle = NSDateFormatterLongStyle;
        _dayFormat.timeStyle = NSDateFormatterNoStyle;
        _dayFormat.doesRelativeDateFormatting = YES;
        _bodyFont = [NSFont systemFontOfSize:14];
        _timeFont = [NSFont systemFontOfSize:10.5];
        _separatorFont = [NSFont systemFontOfSize:11.5 weight:NSFontWeightSemibold];
        _atBottom = YES;
        _lastDay = _firstDay = NSIntegerMin;
        _test = getenv("FS_WHATS_NATIVE_HISTORY_SPIKE_TEST") != NULL;
        _frostKeys = [@[@"", @""] mutableCopy];
        _frostReps = [@[NSNull.null, NSNull.null] mutableCopy];
        _frostRects = [@[[NSValue valueWithRect:NSZeroRect], [NSValue valueWithRect:NSZeroRect]] mutableCopy];
        _frostOffsets = [@[@0, @0] mutableCopy];
    }
    return self;
}

- (CGFloat)maxText { return MIN(floor(self.width * 0.75), 560) - 2 * kPadH; }

- (NSParagraphStyle *)styleFor:(int)kind tight:(CGFloat)tight {
    NSNumber *key = @(kind * 100000 + (int)tight);
    NSParagraphStyle *cached = self.styles[key];
    if (cached) return cached;
    NSMutableParagraphStyle *p = [NSMutableParagraphStyle new];
    p.paragraphSpacingBefore = 15;
    p.lineBreakMode = NSLineBreakByWordWrapping;
    CGFloat head = kind == kMessageIn ? kMargin + kPadH : self.width - kMargin - kPadH - tight;
    CGFloat tail = kind == kMessageIn ? -(self.width - head - tight) : -(kMargin + kPadH);
    p.firstLineHeadIndent = p.headIndent = MAX(head, 0);
    p.tailIndent = MIN(tail, 0);
    self.styles[key] = p;
    return p;
}

- (NSDictionary *)attrs:(int)kind font:(NSFont *)font color:(NSColor *)c {
    return @{NSFontAttributeName: font, NSForegroundColorAttributeName: c, kKind: @(kind)};
}

// Measures `p` (without any paragraph style) and sets the indents that wrap it.
- (void)restyle:(NSMutableAttributedString *)p kind:(int)kind {
    [p removeAttribute:NSParagraphStyleAttributeName range:NSMakeRange(0, p.length)];
    NSRect box = [p boundingRectWithSize:NSMakeSize([self maxText], CGFLOAT_MAX)
                                 options:NSStringDrawingUsesLineFragmentOrigin | NSStringDrawingUsesFontLeading];
    CGFloat tight = MIN(ceil(NSWidth(box)) + 1, [self maxText]);
    [p addAttribute:NSParagraphStyleAttributeName value:[self styleFor:kind tight:tight] range:NSMakeRange(0, p.length)];
}

// One message paragraph, newline included, shrink-wrapped to the current width.
- (NSAttributedString *)message:(const FSHItem *)item {
    int kind = item->from_me ? kMessageOut : kMessageIn;
    NSMutableAttributedString *p = [[NSMutableAttributedString alloc] initWithString:str(item->text)
                                                                          attributes:[self attrs:kind font:self.bodyFont color:self.textColor]];
    NSString *time = [self.timeFormat stringFromDate:[NSDate dateWithTimeIntervalSince1970:item->ts]];
    [p appendAttributedString:[[NSAttributedString alloc] initWithString:[@"  " stringByAppendingString:time]
                                                              attributes:[self attrs:kind font:self.timeFont color:self.dimColor]]];
    [self restyle:p kind:kind];
    NSParagraphStyle *style = [p attribute:NSParagraphStyleAttributeName atIndex:0 effectiveRange:NULL];
    [p appendAttributedString:[[NSAttributedString alloc] initWithString:@"\n"
                                                              attributes:@{NSFontAttributeName: self.bodyFont, kKind: @(kind),
                                                                           NSParagraphStyleAttributeName: style}]];
    return p;
}

- (NSInteger)dayOf:(int64_t)ts {
    return [self.calendar ordinalityOfUnit:NSCalendarUnitDay inUnit:NSCalendarUnitEra forDate:[NSDate dateWithTimeIntervalSince1970:ts]];
}

- (NSAttributedString *)separator:(int64_t)ts {
    NSMutableParagraphStyle *p = [NSMutableParagraphStyle new];
    p.alignment = NSTextAlignmentCenter;
    p.paragraphSpacingBefore = 22;
    p.paragraphSpacing = 4;
    NSString *label = [self.dayFormat stringFromDate:[NSDate dateWithTimeIntervalSince1970:ts]];
    NSMutableDictionary *a = [[self attrs:kSeparator font:self.separatorFont color:self.pillText] mutableCopy];
    a[NSParagraphStyleAttributeName] = p;
    return [[NSAttributedString alloc] initWithString:[label stringByAppendingString:@"\n"] attributes:a];
}

// Items oldest first, with a separator before the first message of each day.
- (NSAttributedString *)build:(const FSHItem *)items count:(size_t)count after:(NSInteger *)day {
    NSMutableAttributedString *out = [NSMutableAttributedString new];
    for (size_t i = 0; i < count; i++) {
        NSInteger d = [self dayOf:items[i].ts];
        if (d != *day) { [out appendAttributedString:[self separator:items[i].ts]]; *day = d; }
        [out appendAttributedString:[self message:&items[i]]];
    }
    return out;
}

- (CGFloat)offset { return self.scroll.contentView.bounds.origin.y; }
// The text scrolls under the header and the composer: the insets are the room they take.
- (CGFloat)minOffset { return -self.scroll.contentInsets.top; }
- (CGFloat)maxOffset { return MAX([self minOffset], NSHeight(self.text.frame) - NSHeight(self.scroll.contentView.bounds) + self.scroll.contentInsets.bottom); }

- (void)scrollTo:(CGFloat)y {
    BOOL was = self.programmatic;
    self.programmatic = YES;
    NSClipView *clip = self.scroll.contentView;
    [clip scrollToPoint:NSMakePoint(0, MIN(MAX(y, [self minOffset]), [self maxOffset]))];
    [self.scroll reflectScrolledClipView:clip];
    self.programmatic = was;
}

- (void)scrollToBottom {
    NSUInteger n = self.storage.length;
    NSUInteger from = n > 6000 ? n - 6000 : 0;
    [self.layout ensureLayoutForCharacterRange:NSMakeRange(from, n - from)];
    [self.text sizeToFit];
    [self scrollTo:[self maxOffset]];
}

- (NSRect)lineOfChar:(NSUInteger)ch {
    return [self.layout lineFragmentRectForGlyphAtIndex:[self.layout glyphIndexForCharacterAtIndex:ch] effectiveRange:NULL];
}

// The paragraph under the viewport's top, and where its first line sits in the viewport.
- (NSUInteger)anchorChar:(CGFloat *)y {
    if (!self.storage.length) { *y = 0; return 0; }
    CGFloat top = MAX([self offset] + self.scroll.contentInsets.top - self.text.textContainerOrigin.y, 0);
    NSUInteger glyph = [self.layout glyphIndexForPoint:NSMakePoint(self.width / 2, top) inTextContainer:self.text.textContainer fractionOfDistanceThroughGlyph:NULL];
    NSUInteger ch = [self.layout characterIndexForGlyphAtIndex:glyph];
    NSUInteger start;
    [self.storage.string getParagraphStart:&start end:NULL contentsEnd:NULL forRange:NSMakeRange(MIN(ch, self.storage.length - 1), 0)];
    *y = NSMinY([self lineOfChar:start]) + self.text.textContainerOrigin.y - [self offset];
    return start;
}

- (NSString *)preview:(NSUInteger)start {
    NSUInteger n = MIN(28, self.storage.length - start);
    return [self.storage.string substringWithRange:NSMakeRange(start, n)];
}

// Re-wraps every bubble for a new width, keeping the top message where it is.
- (void)rewrap {
    CGFloat y = 0;
    CFAbsoluteTime t0 = CFAbsoluteTimeGetCurrent();
    self.programmatic = YES;
    BOOL bottom = self.atBottom;
    NSUInteger anchor = bottom ? 0 : [self anchorChar:&y];
    [self.styles removeAllObjects];
    self.contentVersion++;
    NSString *s = self.storage.string;
    [self.storage beginEditing];
    NSUInteger at = 0;
    while (at < s.length) {
        NSUInteger start, next, contents;
        [s getParagraphStart:&start end:&next contentsEnd:&contents forRange:NSMakeRange(at, 0)];
        at = next;
        NSNumber *kind = [self.storage attribute:kKind atIndex:start effectiveRange:NULL];
        if (!kind || kind.intValue == kSeparator) continue;
        NSMutableAttributedString *p = [[self.storage attributedSubstringFromRange:NSMakeRange(start, contents - start)] mutableCopy];
        [self restyle:p kind:kind.intValue];
        NSParagraphStyle *style = [p attribute:NSParagraphStyleAttributeName atIndex:0 effectiveRange:NULL];
        [self.storage addAttribute:NSParagraphStyleAttributeName value:style range:NSMakeRange(start, next - start)];
    }
    [self.storage endEditing];
    CFAbsoluteTime styled = CFAbsoluteTimeGetCurrent();
    if (bottom) {
        [self scrollToBottom];
    } else {
        [self.layout ensureLayoutForCharacterRange:NSMakeRange(0, MIN(anchor + 1, self.storage.length))];
        [self scrollTo:NSMinY([self lineOfChar:anchor]) + self.text.textContainerOrigin.y - y];
    }
    self.programmatic = NO;
    self.atBottom = bottom;
    if (self.test) hlog([NSString stringWithFormat:@"rewrap: measuring and styling %.1f ms, layout %.1f ms", (styled - t0) * 1000, (CFAbsoluteTimeGetCurrent() - styled) * 1000]);
}

// Older messages above the first one, keeping what the reader sees where it is.
- (void)prepend:(const FSHItem *)items count:(size_t)count {
    if (!count) return;
    BOOL wasBottom = self.atBottom;
    self.programmatic = YES;
    CGFloat before = 0;
    NSUInteger anchor = [self anchorChar:&before];
    NSInteger day = NSIntegerMin;
    NSAttributedString *chunk = [self build:items count:count after:&day];
    NSInteger newestDay = [self dayOf:items[count - 1].ts];
    NSUInteger removed = 0;
    [self.storage beginEditing];
    // The old first day's separator goes when the new chunk already ends that day.
    NSNumber *k = self.storage.length ? [self.storage attribute:kKind atIndex:0 effectiveRange:NULL] : nil;
    if (k && k.intValue == kSeparator && newestDay == self.firstDay) {
        NSUInteger next;
        [self.storage.string getParagraphStart:NULL end:&next contentsEnd:NULL forRange:NSMakeRange(0, 0)];
        [self.storage deleteCharactersInRange:NSMakeRange(0, next)];
        removed = next;
    }
    [self.storage insertAttributedString:chunk atIndex:0];
    [self.storage endEditing];
    self.firstDay = [self dayOf:items[0].ts];
    self.messages += count;
    NSUInteger moved = anchor >= removed ? anchor - removed + chunk.length : chunk.length;
    [self.layout ensureLayoutForCharacterRange:NSMakeRange(0, MIN(moved + 1, self.storage.length))];
    [self.text sizeToFit];
    if (!self.atBottom) [self scrollTo:NSMinY([self lineOfChar:moved]) + self.text.textContainerOrigin.y - before];
    CGFloat after;
    [self anchorChar:&after];
    self.lastDrift = after - before;
    self.askedOlder = NO;
    self.programmatic = NO;
    self.atBottom = wasBottom;
}

- (void)selectionChanged:(NSNotification *)n {
    self.contentVersion++;
    [self scheduleFrost];
}

- (void)scheduleFrost {
    if (self.frostScheduled) return;
    self.frostScheduled = YES;
    dispatch_async(dispatch_get_main_queue(), ^{
        self.frostScheduled = NO;
        frostRefresh(self);
    });
}

- (void)scrolled:(NSNotification *)n {
    frostRefresh(self);
    if (self.programmatic || !self.built) return;
    // The document grew or shrank as layout replaced estimates: not the reader's doing.
    if (fabs(NSHeight(self.text.frame) - self.lastHeight) > 0.5) {
        self.lastHeight = NSHeight(self.text.frame);
        if (self.atBottom) [self scrollTo:[self maxOffset]];
        return;
    }
    BOOL was = self.atBottom;
    self.atBottom = [self offset] >= [self maxOffset] - 4;
    if (self.test && was != self.atBottom) hlog([NSString stringWithFormat:@"at_bottom %d -> %d (offset %.1f max %.1f height %.1f)", was, self.atBottom, [self offset], [self maxOffset], NSHeight(self.text.frame)]);
    if (!self.askedOlder && self.notify && [self offset] < 600 + [self minOffset]) {
        self.askedOlder = YES;
        if (self.test) hlog([NSString stringWithFormat:@"near the top (offset %.0f): asking for older messages", [self offset]]);
        self.notify(1, 0);
    }
}

// Estimated heights settle as layout reaches new text; a view pinned to the bottom stays there.
- (void)framed:(NSNotification *)n {
    frostRefresh(self);
    self.lastHeight = NSHeight(self.text.frame);
    if (self.atBottom && !self.programmatic) [self scrollTo:[self maxOffset]];
}

- (void)hintPressed:(NSButton *)b { if (self.notify) self.notify((int32_t)b.tag, 0); }
- (void)toastPressed:(NSButton *)b { if (self.notify) self.notify((int32_t)(b.tag / 1000), b.tag % 1000); }
- (void)hoverPressed:(NSButton *)b { if (self.notify) self.notify((int32_t)b.tag, (int64_t)self.hoverStart); }

- (void)hideHover {
    if (@available(macOS 26.0, *)) self.hoverBar.hidden = YES;
    self.hoverStart = NSNotFound;
}

// The reaction, reply and forward buttons beside the bubble under the pointer: system glass,
// shown while the pointer is on the bubble or the buttons.
- (void)hoverAt:(NSPoint)point {
    if (@available(macOS 26.0, *)); else return;
    if (!self.storage.length) return;
    if (!self.hoverBar.hidden && NSPointInRect(point, NSInsetRect(self.hoverBar.frame, -8, -8))) return;
    NSPoint origin = self.text.textContainerOrigin;
    NSPoint inContainer = NSMakePoint(point.x - origin.x, point.y - origin.y);
    CGFloat fraction;
    NSUInteger glyph = [self.layout glyphIndexForPoint:inContainer inTextContainer:self.text.textContainer fractionOfDistanceThroughGlyph:&fraction];
    NSUInteger ch = [self.layout characterIndexForGlyphAtIndex:MIN(glyph, MAX(self.layout.numberOfGlyphs, 1) - 1)];
    NSUInteger start, contents;
    [self.storage.string getParagraphStart:&start end:NULL contentsEnd:&contents forRange:NSMakeRange(MIN(ch, self.storage.length - 1), 0)];
    NSNumber *kind = [self.storage attribute:kKind atIndex:start effectiveRange:NULL];
    if (!kind || kind.intValue == kSeparator || contents <= start) { [self hideHover]; return; }
    NSRange g = [self.layout glyphRangeForCharacterRange:NSMakeRange(start, contents - start) actualCharacterRange:NULL];
    __block NSRect used = NSZeroRect; __block BOOL any = NO;
    [self.layout enumerateLineFragmentsForGlyphRange:g usingBlock:^(NSRect r __unused, NSRect u, NSTextContainer *t __unused, NSRange rr __unused, BOOL *stop __unused) {
        used = any ? NSUnionRect(used, u) : u; any = YES;
    }];
    if (!any) { [self hideHover]; return; }
    NSRect bubble = NSInsetRect(NSOffsetRect(used, origin.x, origin.y), -kPadH, -kPadV);
    if (!NSPointInRect(point, bubble)) { [self hideHover]; return; }
    if (!self.hoverBar) {
        NSGlassEffectContainerView *bar = [[NSGlassEffectContainerView alloc] initWithFrame:NSMakeRect(0, 0, 96, 28)];
        bar.spacing = 0;
        NSView *holder = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 96, 28)];
        NSArray *symbols = @[@"face.smiling", @"arrowshape.turn.up.left", @"arrowshape.turn.up.right"];
        NSArray *names = @[@"Reaccionar", @"Responder", @"Reenviar"];
        for (int i = 0; i < 3; i++) {
            NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:NSMakeRect(i * 34, 0, 28, 28)];
            glass.cornerRadius = 14;
            NSButton *button = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:symbols[i] accessibilityDescription:names[i]] target:self action:@selector(hoverPressed:)];
            button.bordered = NO;
            button.tag = 6 + i;
            button.contentTintColor = self.textColor;
            button.toolTip = names[i];
            glass.contentView = button;
            [holder addSubview:glass];
        }
        bar.contentView = holder;
        [self.text addSubview:bar];
        self.hoverBar = bar;
    }
    NSRect bar = self.hoverBar.frame;
    bar.origin.x = kind.intValue == kMessageIn ? NSMaxX(bubble) + 8 : NSMinX(bubble) - 8 - NSWidth(bar);
    bar.origin.y = NSMidY(bubble) - NSHeight(bar) / 2;
    self.hoverBar.frame = bar;
    self.hoverBar.hidden = NO;
    self.hoverStart = start;
}

@end

static char historyKey;

static FSHController *controllerFor(NSView *host, BOOL make, FSHNotify notify) {
    FSHController *c = objc_getAssociatedObject(host, &historyKey);
    if (c || !make) return c;
    c = [FSHController new];
    c.host = host;
    c.notify = notify;
    c.storage = [NSTextStorage new];
    c.layout = [NSLayoutManager new];
    c.layout.allowsNonContiguousLayout = getenv("FS_WHATS_NATIVE_HISTORY_SPIKE_LAZY") != NULL;
    [c.storage addLayoutManager:c.layout];
    NSTextContainer *tc = [[NSTextContainer alloc] initWithSize:NSMakeSize(400, CGFLOAT_MAX)];
    tc.lineFragmentPadding = 0;
    tc.widthTracksTextView = YES;
    [c.layout addTextContainer:tc];
    FSHText *text = [[FSHText alloc] initWithFrame:NSMakeRect(0, 0, 400, 100) textContainer:tc];
    text.owner = c;
    text.editable = NO;
    text.selectable = YES;
    text.richText = YES;
    text.drawsBackground = NO;
    text.textContainerInset = NSMakeSize(0, 12);
    text.verticallyResizable = YES;
    text.horizontallyResizable = NO;
    text.autoresizingMask = NSViewWidthSizable;
    text.minSize = NSMakeSize(0, 0);
    text.maxSize = NSMakeSize(CGFLOAT_MAX, CGFLOAT_MAX);
    text.usesFontPanel = NO;
    text.allowsUndo = NO;
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSZeroRect];
    scroll.drawsBackground = NO;
    scroll.contentView.drawsBackground = NO;
    scroll.borderType = NSNoBorder;
    scroll.hasVerticalScroller = YES;
    scroll.hasHorizontalScroller = NO;
    scroll.autohidesScrollers = YES;
    scroll.scrollerStyle = NSScrollerStyleOverlay;
    scroll.automaticallyAdjustsContentInsets = NO;
    scroll.documentView = text;
    scroll.contentView.postsBoundsChangedNotifications = YES;
    text.postsFrameChangedNotifications = YES;
    [NSNotificationCenter.defaultCenter addObserver:c selector:@selector(scrolled:) name:NSViewBoundsDidChangeNotification object:scroll.contentView];
    [NSNotificationCenter.defaultCenter addObserver:c selector:@selector(selectionChanged:) name:NSTextViewDidChangeSelectionNotification object:text];
    [NSNotificationCenter.defaultCenter addObserver:c selector:@selector(framed:) name:NSViewFrameDidChangeNotification object:text];
    [scroll setAccessibilityElement:YES];
    [scroll setAccessibilityLabel:@"Mensajes"];
    c.scroll = scroll;
    c.text = text;
    [host addSubview:scroll];
    objc_setAssociatedObject(host, &historyKey, c, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return c;
}

static void report(FSHController *c, FSHState *out) {
    if (!out) return;
    out->exists = 1;
    out->offset = [c offset];
    out->max_offset = [c maxOffset];
    out->messages = c.messages;
    out->at_bottom = c.atBottom;
}

static void fullLayout(FSHController *c) {
    NSLayoutManager *lm = c.layout;
    NSString *s = c.storage.string;
    // Exact total height, by laying out everything once.
    CFAbsoluteTime t0 = CFAbsoluteTimeGetCurrent();
    CGFloat estimated = NSHeight(c.text.frame);
    [lm ensureLayoutForCharacterRange:NSMakeRange(0, s.length)];
    [c.text sizeToFit];
    hlog([NSString stringWithFormat:@"full layout of %lu chars: %.1f ms; document height estimated %.0f pt, exact %.0f pt", (unsigned long)s.length, (CFAbsoluteTimeGetCurrent() - t0) * 1000, estimated, NSHeight(c.text.frame)]);
    [c scrollTo:[c maxOffset]];
    c.atBottom = YES;
}

// Checks of the spike, run once the content is up (FS_WHATS_NATIVE_HISTORY_SPIKE_TEST=1).
// The whole window as the compositor draws it (the system's own image of this process's window),
// written as a PNG. CGWindowListCreateImage is looked up at run time: the SDK marks it obsolete.
static void windowShot(FSHController *c, const char *path) {
    typedef CGImageRef (*Capture)(CGRect, uint32_t, uint32_t, uint32_t);
    Capture capture = (Capture)dlsym(RTLD_DEFAULT, "CGWindowListCreateImage");
    if (!capture) { hlog(@"window shot: CGWindowListCreateImage is missing"); return; }
    // kCGWindowListOptionIncludingWindow = 1 << 3, kCGWindowImageBoundsIgnoreFraming = 1 << 0
    CGImageRef image = capture(CGRectNull, 1 << 3, (uint32_t)c.host.window.windowNumber, 1);
    if (!image) { hlog(@"window shot: the system returned no image"); return; }
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithCGImage:image];
    [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:@(path) atomically:YES];
    hlog([NSString stringWithFormat:@"window shot written: %zu x %zu", CGImageGetWidth(image), CGImageGetHeight(image)]);
    CGImageRelease(image);
}

// Takes the window's image `seconds` from now, on the main queue (demo comparisons, spike on or off).
void fs_history_window_shot_after(void *view, const char *path, double seconds) {
    NSView *host = (__bridge NSView *)view;
    NSString *file = @(path);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(seconds * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        FSHController *c = objc_getAssociatedObject(host, &historyKey);
        if (!c) c = [FSHController new];
        c.host = host;
        windowShot(c, file.UTF8String);
    });
}

static void selfTest(FSHController *c) {
    NSLayoutManager *lm = c.layout;
    NSString *s = c.storage.string;
    // Variable heights: lines per message over the last 200 messages.
    NSMutableDictionary *heights = [NSMutableDictionary new];
    NSUInteger at = s.length, seen = 0;
    while (at > 0 && seen < 200) {
        NSUInteger start, next;
        [s getParagraphStart:&start end:&next contentsEnd:NULL forRange:NSMakeRange(at - 1, 0)];
        at = start;
        NSNumber *k = [c.storage attribute:kKind atIndex:start effectiveRange:NULL];
        if (!k || k.intValue == kSeparator) continue;
        seen++;
        NSRange g = [lm glyphRangeForCharacterRange:NSMakeRange(start, next - start) actualCharacterRange:NULL];
        __block int lines = 0; __block CGFloat h = 0;
        [lm enumerateLineFragmentsForGlyphRange:g usingBlock:^(NSRect r, NSRect u __unused, NSTextContainer *t __unused, NSRange rr __unused, BOOL *stop __unused) { lines++; h += NSHeight(r); }];
        NSString *key = [NSString stringWithFormat:@"%02d lines", lines];
        NSArray *prev = heights[key];
        heights[key] = @[@(prev ? [prev[0] intValue] + 1 : 1), @(h)];
    }
    NSMutableString *desc = [NSMutableString new];
    for (NSString *key in [heights.allKeys sortedArrayUsingSelector:@selector(compare:)])
        [desc appendFormat:@"[%@ x%@ -> %.1f pt] ", key, heights[key][0], [heights[key][1] doubleValue]];
    hlog([NSString stringWithFormat:@"heights, last 200 messages: %@", desc]);
    NSMutableString *order = [NSMutableString new];
    NSArray *subs = c.host.subviews;
    for (NSUInteger i = 0; i < subs.count; i++) [order appendFormat:@"%lu:%@%@ ", (unsigned long)i, NSStringFromClass([subs[i] class]), subs[i] == c.scroll ? @"(history)" : @""];
    hlog([NSString stringWithFormat:@"host subviews bottom to top: %@; history is a direct child: %d, lowest: %d", order, c.scroll.superview == c.host, subs.firstObject == c.scroll]);
    hlog([NSString stringWithFormat:@"start: offset=%.1f max=%.1f at_bottom=%d doc=%.0f pt viewport=%.0f pt", [c offset], [c maxOffset], c.atBottom, NSHeight(c.text.frame), NSHeight(c.scroll.contentView.bounds)]);
    // Continuous selection across rows, copied through a private pasteboard.
    NSUInteger a = s.length - 1, hops = 0, b = 0;
    while (a > 0 && hops < 4) {
        NSUInteger st;
        [s getParagraphStart:&st end:NULL contentsEnd:NULL forRange:NSMakeRange(a - 1, 0)];
        a = st;
        hops++;
        if (hops == 1) b = st;
    }
    NSRange sel = NSMakeRange(a + 3, b + 5 - a - 3);
    [c.text setSelectedRange:sel];
    NSPasteboard *pb = [NSPasteboard pasteboardWithUniqueName];
    [pb declareTypes:@[NSPasteboardTypeString] owner:nil];
    BOOL wrote = [c.text writeSelectionToPasteboard:pb types:@[NSPasteboardTypeString]];
    hlog([NSString stringWithFormat:@"writeSelection=%d selectedRange=%@ writable=%@", wrote, NSStringFromRange(c.text.selectedRange), c.text.writablePasteboardTypes]);
    NSString *copied = [pb stringForType:NSPasteboardTypeString] ?: c.text.accessibilitySelectedText ?: @"";
    NSUInteger breaks = [[copied componentsSeparatedByString:@"\n"] count] - 1;
    hlog([NSString stringWithFormat:@"selection over %lu paragraphs: copied %lu chars with %lu line breaks, equals the storage slice: %d",
          (unsigned long)hops, (unsigned long)copied.length, (unsigned long)breaks, [copied isEqualToString:[s substringWithRange:sel]]]);
    [pb releaseGlobally];
    [c.text setSelectedRange:NSMakeRange(0, 0)];
    const char *shot = getenv("FS_WHATS_NATIVE_HISTORY_SPIKE_SHOT");
    if (shot) {
        NSBitmapImageRep *rep = [c.scroll bitmapImageRepForCachingDisplayInRect:c.scroll.bounds];
        [c.scroll cacheDisplayInRect:c.scroll.bounds toBitmapImageRep:rep];
        [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:@(shot) atomically:YES];
        hlog(@"shot written");
    }
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(5.0 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{ fullLayout(c); });
    // Rapid consecutive scrolls: after each one the frost must already match the offset, in the same pass.
    {
        int mismatches = 0, steps = 0;
        c.frostCount = 0; c.frostTotal = 0; c.frostMax = 0;
        CGFloat start = [c offset];
        for (int i = 0; i < 60; i++) {
            NSClipView *clip = c.scroll.contentView;
            [clip scrollToPoint:NSMakePoint(0, MIN(MAX(start - 37.0 * (i + 1), [c minOffset]), [c maxOffset]))];
            [c.scroll reflectScrolledClipView:clip];
            steps++;
            for (int b = 0; b < 2; b++) {
                BOOL shown = b == 0 ? c.topShown : c.bottomShown;
                if (shown && fabs([c.frostOffsets[b] doubleValue] - [c offset]) > 0.01) mismatches++;
            }
        }
        hlog([NSString stringWithFormat:@"rapid scroll: %d steps, %d band/offset mismatches; %ld refreshes, mean %.2f ms, max %.2f ms (debug build, two bands each)", steps, mismatches, (long)c.frostCount, c.frostCount ? c.frostTotal / c.frostCount : 0, c.frostMax]);
        c.atBottom = NO;
    }
    // Layer order: the composer's glass must stay above the history, and shown.
    for (NSUInteger i = 0; i < c.host.subviews.count; i++) {
        NSView *v = c.host.subviews[i];
        if ([NSStringFromClass(v.class) isEqualToString:@"FSComposerGlass"])
            hlog([NSString stringWithFormat:@"composer glass at index %lu (history at %lu), hidden=%d, frame %@", (unsigned long)i, (unsigned long)[c.host.subviews indexOfObject:c.scroll], v.hidden, NSStringFromRect(v.frame)]);
    }
    hlog([NSString stringWithFormat:@"rects (host %@): history %@ insets top %.0f bottom %.0f; band %@ hidden=%d; chip glass %@; hint %@; order band<chip: %d, history<band: %d",
          NSStringFromSize(c.host.bounds.size), NSStringFromRect(c.scroll.frame), c.scroll.contentInsets.top, c.scroll.contentInsets.bottom,
          NSStringFromRect(c.bandView.frame), c.bandView.hidden, NSStringFromRect(c.chipGlass.frame), NSStringFromRect(c.hintView.frame),
          [c.host.subviews indexOfObject:c.bandView] < [c.host.subviews indexOfObject:c.chipLayer],
          [c.host.subviews indexOfObject:c.scroll] < [c.host.subviews indexOfObject:c.bandView]]);
    const char *wshot = getenv("FS_WHATS_NATIVE_HISTORY_SPIKE_WINDOW_SHOT");
    if (wshot) windowShot(c, wshot);
    hlog([NSString stringWithFormat:@"hint row shown=%d toasts view=%d", c.hintView && !c.hintView.hidden, c.toastView != nil]);
    // Hover: the buttons appear beside the bubble under the pointer.
    if (@available(macOS 26.0, *)) {
        NSRect vis = c.text.visibleRect;
        for (CGFloat y = NSMaxY(vis) - 30; y > NSMinY(vis) && (!c.hoverBar || c.hoverBar.hidden); y -= 9)
            for (CGFloat x = 70; x < NSWidth(vis); x += NSWidth(vis) - 140) { [c hoverAt:NSMakePoint(x, y)]; if (c.hoverBar && !c.hoverBar.hidden) break; }
        hlog([NSString stringWithFormat:@"hover buttons: shown=%d frame %@", c.hoverBar && !c.hoverBar.hidden, c.hoverBar ? NSStringFromRect(c.hoverBar.frame) : @"-"]);
        [c hideHover];
    }
    // A narrower window re-wraps every bubble and keeps the bottom.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(3.0 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        [c scrollTo:[c maxOffset]];
        c.atBottom = YES;
        NSWindow *w = c.host.window;
        NSSize size = w.contentView.frame.size;
        [w setContentSize:NSMakeSize(size.width - 140, size.height)];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.7 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            hlog([NSString stringWithFormat:@"after resize: width %.0f at_bottom=%d offset %.1f max %.1f", c.width, c.atBottom, [c offset], [c maxOffset]]);
        });
    });
    // Scrolling by the reader to near the top asks Rust for older rows (the prepend check follows).
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.5 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        NSClipView *clip = c.scroll.contentView;
        [clip scrollToPoint:NSMakePoint(0, 300)];
        [c.scroll reflectScrolledClipView:clip];
    });
}

@interface FSHBody : NSView
@end
@implementation FSHBody
- (BOOL)isFlipped { return YES; }
@end

@interface FSHPass : NSView
@end
@implementation FSHPass
- (NSView *)hitTest:(NSPoint)point {
    NSView *v = [super hitTest:point];
    return v == self ? nil : v;
}
- (BOOL)isFlipped { return YES; }
@end

static NSTextField *label(NSFont *font) {
    NSTextField *t = [NSTextField labelWithString:@""];
    t.font = font;
    t.lineBreakMode = NSLineBreakByTruncatingTail;
    t.drawsBackground = NO;
    return t;
}

// The header's title chip: system glass over the history, so the messages show blurred through it,
// with the avatar beside it. Clicks go through to egui's (invisible) info button.
static void applyChip(FSHController *c, const FSHFrame *f, CGFloat scale, NSView *host) {
    if (@available(macOS 26.0, *)) {} else return;
    const FSHChip *k = &f->chip;
    if (!c.chipLayer) {
        FSHPass *layer = [[FSHPass alloc] initWithFrame:NSZeroRect];
        NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:NSZeroRect];
        // FS_WHATS_NATIVE_HISTORY_SPIKE_GLASS=clear tries the clearer glass for comparison.
        const char *style = getenv("FS_WHATS_NATIVE_HISTORY_SPIKE_GLASS");
        if (style && !strcmp(style, "clear")) glass.style = NSGlassEffectViewStyleClear;
        NSView *body = [[FSHBody alloc] initWithFrame:NSZeroRect];
        c.chipName = label([NSFont systemFontOfSize:14 weight:NSFontWeightSemibold]);
        c.chipSub = label([NSFont systemFontOfSize:11.5]);
        [body addSubview:c.chipName];
        [body addSubview:c.chipSub];
        glass.contentView = body;
        [layer addSubview:glass];
        NSView *avatar = [[NSView alloc] initWithFrame:NSZeroRect];
        avatar.wantsLayer = YES;
        avatar.layer.masksToBounds = YES;
        c.avatarImage = [[NSImageView alloc] initWithFrame:NSZeroRect];
        c.avatarImage.imageScaling = NSImageScaleProportionallyUpOrDown;
        c.avatarLabel = label([NSFont systemFontOfSize:16 weight:NSFontWeightSemibold]);
        c.avatarLabel.alignment = NSTextAlignmentCenter;
        [avatar addSubview:c.avatarLabel];
        [avatar addSubview:c.avatarImage];
        [layer addSubview:avatar];
        c.avatarView = avatar;
        c.chipGlass = glass;
        c.chipLayer = layer;
        [host addSubview:layer positioned:NSWindowAbove relativeTo:c.scroll];
    }
    c.chipLayer.hidden = f->hidden;
    c.chipGlass.hidden = !k->shown;
    c.avatarView.hidden = !k->shown;
    c.badgeView.hidden = YES;
    for (NSView *dot in c.dotViews) dot.hidden = YES;
    if (!k->shown) return;
    NSRect bounds = host.bounds;
    c.chipLayer.frame = bounds;
    // The layer is flipped, so egui's top-left rectangles go in as they are.
    NSRect g = NSMakeRect(k->glass[0] * scale, k->glass[1] * scale, k->glass[2] * scale, k->glass[3] * scale);
    NSRect a = NSMakeRect(k->avatar[0] * scale, k->avatar[1] * scale, k->avatar[2] * scale, k->avatar[3] * scale);
    c.chipGlass.frame = g;
    c.chipGlass.cornerRadius = k->radius * scale;
    NSView *body = c.chipGlass.contentView;
    body.frame = NSMakeRect(0, 0, NSWidth(g), NSHeight(g));
    c.chipName.stringValue = str(k->title);
    c.chipSub.stringValue = str(k->subtitle);
    c.chipName.textColor = color(k->text);
    c.chipSub.textColor = color(k->sub);
    BOOL two = k->subtitle.len > 0;
    CGFloat padX = 14 * scale;
    // egui measured the text with its own font; the pill grows to what AppKit sets, never clips it.
    CGFloat nameW = ceil([c.chipName.stringValue sizeWithAttributes:@{NSFontAttributeName: c.chipName.font}].width) + 10, subTextW = ceil([c.chipSub.stringValue sizeWithAttributes:@{NSFontAttributeName: c.chipSub.font}].width) + 10;
    CGFloat dotsW = k->dot_count ? 6 + k->dot_count * (7 * scale + 3) : 0;
    CGFloat want = MAX(nameW, (k->subtitle.len ? subTextW : 0) + dotsW) + 2 * padX;
    if (want > NSWidth(g)) {
        g.size.width = want;
        c.chipGlass.frame = g;
        body.frame = NSMakeRect(0, 0, NSWidth(g), NSHeight(g));
    }
    CGFloat w = NSWidth(g) - 2 * padX;
    CGFloat nameH = ceil(c.chipName.intrinsicContentSize.height), subH = two ? ceil(c.chipSub.intrinsicContentSize.height) : 0;
    CGFloat top = (NSHeight(g) - nameH - subH) / 2;
    c.chipName.frame = NSMakeRect(padX, top, w, nameH);
    c.chipSub.hidden = !two;
    c.chipSub.frame = NSMakeRect(padX, top + nameH, w, subH);
    c.avatarView.frame = a;
    c.avatarView.layer.cornerRadius = NSWidth(a) / 2;
    c.avatarView.layer.backgroundColor = color(k->fill).CGColor;
    c.avatarImage.frame = c.avatarView.bounds;
    c.avatarLabel.stringValue = str(k->initials).uppercaseString;
    c.avatarLabel.textColor = color(k->on_avatar);
    c.avatarLabel.frame = NSMakeRect(0, (NSHeight(a) - 20) / 2, NSWidth(a), 20);
    NSString *path = str(k->picture);
    if (![path isEqualToString:c.picturePath ?: @""]) {
        c.picturePath = path;
        c.avatarImage.image = path.length ? [[NSImage alloc] initWithContentsOfFile:path] : nil;
    }
    c.avatarLabel.hidden = c.avatarImage.image != nil;
    // The disappearing-messages badge on the avatar's corner.
    if (!c.badgeView) {
        NSView *badge = [[NSView alloc] initWithFrame:NSZeroRect];
        badge.wantsLayer = YES;
        NSImageView *icon = [NSImageView imageViewWithImage:[NSImage imageWithSystemSymbolName:@"timer" accessibilityDescription:@"Mensajes temporales"]];
        icon.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:9 weight:NSFontWeightBold];
        icon.contentTintColor = NSColor.secondaryLabelColor;
        icon.tag = 77;
        [badge addSubview:icon];
        c.badgeView = badge;
        [c.chipLayer addSubview:badge];
    }
    CGFloat bd = 16 * scale;
    c.badgeView.hidden = !k->badge;
    c.badgeView.frame = NSMakeRect(NSMaxX(a) - bd + 2, NSMaxY(a) - bd + 2, bd, bd);
    c.badgeView.layer.cornerRadius = bd / 2;
    c.badgeView.layer.backgroundColor = NSColor.windowBackgroundColor.CGColor;
    [c.badgeView viewWithTag:77].frame = NSInsetRect(c.badgeView.bounds, 2, 2);
    // Label dots on the status line.
    if (!c.dotViews) c.dotViews = [NSMutableArray new];
    while (c.dotViews.count < 3) {
        NSView *dot = [[NSView alloc] initWithFrame:NSZeroRect];
        dot.wantsLayer = YES;
        [c.chipLayer addSubview:dot];
        [c.dotViews addObject:dot];
    }
    CGFloat subW = two ? subTextW : 0;
    for (NSUInteger i = 0; i < 3; i++) {
        NSView *dot = c.dotViews[i];
        dot.hidden = i >= k->dot_count;
        if (dot.hidden) continue;
        CGFloat d = 7 * scale;
        dot.frame = NSMakeRect(NSMinX(g) + padX + subW + 6 + i * (d + 3), NSMinY(g) + top + nameH + (subH - d) / 2, d, d);
        dot.layer.cornerRadius = d / 2;
        dot.layer.backgroundColor = color(k->dots[i]).CGColor;
    }
    if (c.test && !c.chipLogged) {
        c.chipLogged = YES;
        hlog([NSString stringWithFormat:@"title chip: glass %@ avatar %@ name '%@' (%.0f x %.0f)", NSStringFromRect(g), NSStringFromRect(a), c.chipName.stringValue.length ? @"set" : @"empty", NSWidth(c.chipName.frame), NSHeight(c.chipName.frame)]);
    }
}


// A frost band over the history: the system blurs what is behind it (a light blur and a little more
// colour, as egui's shader), the chat's colour veils the top (`veil`, with alpha), and both ease to
// nothing at the band's free edge along a smoothstep. `top` bands keep the top and ease out downward
// (the header), the others ease in from the top (above the composer).
// The frost, computed from the history's own pixels so it does not depend on the compositor: the
// strip under the band is drawn into a bitmap, taken to half resolution, blurred with egui's kernel
// (src/ui/glass.wgsl: nine bilinear taps 0.85 texels apart, weights (2 - |x|)(2 - |y|) / 16, colour
// pushed 1.3 away from its luma), and shown as the band's contents. The history itself fades out under
// the band along the inverse of the same smoothstep, so sharp text gives way to blurred text.
typedef struct { uint8_t *a, *b; size_t w, h; } FSHFrostBuf;
static FSHFrostBuf frostBuf[2];

// egui's frost on one strip, with vImage and buffers kept between calls. The kernel's nine bilinear
// taps 0.85 texels apart are separable: per axis (1, 2, 1) / 4 sampled at -0.85, 0 and +0.85, that is the
// weights (0.2125, 0.575, 0.2125) on the three texels, so one 3 x 3 convolution is the same filter
// (edges replicate, as the shader clamps its taps). Then colour goes 1.3 away from the luma.
static CGImageRef frostImage(NSBitmapImageRep *rep, int slot) {
    CGImageRef source = rep.CGImage;
    if (!source) return NULL;
    size_t w = MAX(CGImageGetWidth(source) / 2, 2), h = MAX(CGImageGetHeight(source) / 2, 2);
    FSHFrostBuf *fb = &frostBuf[slot];
    if (fb->w != w || fb->h != h) {
        free(fb->a);
        free(fb->b);
        fb->a = malloc(w * h * 4);
        fb->b = malloc(w * h * 4);
        fb->w = w;
        fb->h = h;
    }
    memset(fb->a, 0, w * h * 4);
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef in = CGBitmapContextCreate(fb->a, w, h, 8, w * 4, space, kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGContextSetInterpolationQuality(in, kCGInterpolationHigh);
    CGContextDrawImage(in, CGRectMake(0, 0, w, h), source);
    CGContextRelease(in);
    vImage_Buffer from = {fb->a, h, w, w * 4}, to = {fb->b, h, w, w * 4};
    static const int16_t kernel[9] = {441, 1218, 441, 1218, 3364, 1218, 441, 1218, 441};
    vImageConvolve_ARGB8888(&from, &to, NULL, 0, 0, kernel, 3, 3, 10000, NULL, kvImageEdgeExtend);
    // dest[j] = sum over i of src[i] * matrix[i * 4 + j]; channels are R, G, B, A.
    static const int16_t saturate[16] = {
        1236, -64, -64, 0,
        -215, 1086, -215, 0,
        -22, -22, 1278, 0,
        0, 0, 0, 1000};
    vImageMatrixMultiply_ARGB8888(&to, &from, saturate, 1000, NULL, NULL, kvImageNoFlags);
    CGContextRef out = CGBitmapContextCreate(fb->a, w, h, 8, w * 4, space, kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGImageRef image = CGBitmapContextCreateImage(out);
    CGContextRelease(out);
    CGColorSpaceRelease(space);
    return image;
}

static NSView *makeBandView(FSHController *c, NSView *host) {
    NSView *band = [[NSView alloc] initWithFrame:NSZeroRect];
    band.wantsLayer = YES;
    CALayer *layer = [CALayer layer];
    CALayer *blurred = [CALayer layer];
    blurred.name = @"blurred";
    blurred.magnificationFilter = kCAFilterLinear;
    blurred.contentsGravity = kCAGravityResize;
    [layer addSublayer:blurred];
    CAGradientLayer *veil = [CAGradientLayer layer];
    veil.name = @"veil";
    [layer addSublayer:veil];
    band.layer = layer;
    [host addSubview:band positioned:NSWindowBelow relativeTo:c.chipLayer];
    return band;
}

static void fillBand(FSHController *c, NSView *band, const FSHBand *k, CGFloat scale, NSView *host, BOOL top) {
    band.hidden = !k->shown;
    if (top) c.topShown = k->shown; else c.bottomShown = k->shown;
    if (!k->shown) { [c scheduleFrost]; return; }
    NSRect r = NSMakeRect(k->rect[0] * scale, k->rect[1] * scale, k->rect[2] * scale, k->rect[3] * scale);
    NSRect tl = r;
    if (!host.isFlipped) r.origin.y = NSHeight(host.bounds) - NSMaxY(r);
    if (!NSEqualRects(band.frame, r)) band.frame = r;
    CALayer *blurred = band.layer.sublayers.firstObject;
    CAGradientLayer *veil = (CAGradientLayer *)band.layer.sublayers.lastObject;
    blurred.frame = band.bounds;
    veil.frame = band.bounds;
    NSString *sig = [NSString stringWithFormat:@"%.1f,%.1f,%d,%d,%d,%d", NSHeight(r), k->ease * scale, k->veil[0], k->veil[1], k->veil[2], k->veil[3]];
    BOOL moved = top ? !NSEqualRects(c.topTL, tl) : !NSEqualRects(c.bottomTL, tl);
    if (top) c.topTL = tl; else c.bottomTL = tl;
    if (moved) [c scheduleFrost];
    if ([sig isEqualToString:[objc_getAssociatedObject(band, &historyKey) description]]) return;
    objc_setAssociatedObject(band, &historyKey, sig, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    CGFloat height = NSHeight(r), ease = MIN(k->ease * scale, height), edge = ease / height;
    NSMutableArray *strengths = [NSMutableArray new], *locations = [NSMutableArray new];
    // Strength along the band (1 = all frost and the whole veil), egui's smoothstep over `ease`.
    if (top) { [strengths addObject:@1]; [locations addObject:@0]; }
    for (int step = 0; step <= 8; step++) {
        CGFloat t = step / 8.0, smooth = t * t * (3 - 2 * t);
        [strengths addObject:@(top ? 1 - smooth : smooth)];
        [locations addObject:@(top ? (1 - edge) + edge * t : edge * t)];
    }
    if (!top) { [strengths addObject:@1]; [locations addObject:@1]; }
    if (top) { c.topStrengths = strengths; c.topLocations = locations; } else { c.bottomStrengths = strengths; c.bottomLocations = locations; }
    NSColor *tint = color(k->veil);
    NSMutableArray *veilColors = [NSMutableArray new], *maskColors = [NSMutableArray new];
    for (NSNumber *n in strengths) {
        [veilColors addObject:(id)[tint colorWithAlphaComponent:tint.alphaComponent * n.doubleValue].CGColor];
        [maskColors addObject:(id)[NSColor.blackColor colorWithAlphaComponent:n.doubleValue].CGColor];
    }
    // Layer space runs up: a start point at y = 1 is the band's top edge.
    veil.startPoint = CGPointMake(0.5, 1);
    veil.endPoint = CGPointMake(0.5, 0);
    veil.colors = veilColors;
    veil.locations = locations;
    CAGradientLayer *mask = [CAGradientLayer layer];
    mask.frame = band.bounds;
    mask.startPoint = CGPointMake(0.5, 1);
    mask.endPoint = CGPointMake(0.5, 0);
    mask.colors = maskColors;
    mask.locations = locations;
    blurred.mask = mask;
    [c scheduleFrost];
}

// The history fades out where the frost fades in: alpha 1 - strength inside each band. It depends on the
// bands' geometry only, never on the scroll position, so it is set when that changes.
static void updateHistoryMask(FSHController *c) {
    CGFloat height = NSHeight(c.scroll.bounds);
    if (height < 2) return;
    NSString *sig = [NSString stringWithFormat:@"%.1f|%d%@|%d%@|%.1f,%.1f|%.1f,%.1f|%.1f", height, c.topShown, c.topStrengths, c.bottomShown, c.bottomStrengths,
                     c.topTL.origin.y, NSHeight(c.topTL), c.bottomTL.origin.y, NSHeight(c.bottomTL), c.scrollTL.y];
    if ([sig isEqualToString:c.maskSignature]) return;
    c.maskSignature = sig;
    NSMutableArray *colors = [NSMutableArray new], *locations = [NSMutableArray new];
    void (^stop)(CGFloat, CGFloat) = ^(CGFloat y, CGFloat alpha) {
        CGFloat at = MIN(MAX(y / height, 0), 1);
        if (locations.count && at < [locations.lastObject doubleValue]) at = [locations.lastObject doubleValue];
        [locations addObject:@(at)];
        [colors addObject:(id)[NSColor.blackColor colorWithAlphaComponent:alpha].CGColor];
    };
    stop(0, 1);
    BOOL shown[2] = {c.topShown, c.bottomShown};
    NSRect tls[2] = {c.topTL, c.bottomTL};
    for (int i = 0; i < 2; i++) {
        NSArray *strengths = i == 0 ? c.topStrengths : c.bottomStrengths, *locs = i == 0 ? c.topLocations : c.bottomLocations;
        if (!shown[i] || !strengths) continue;
        CGFloat y0 = tls[i].origin.y - c.scrollTL.y;
        if (i == 1) stop(y0, 1);
        for (NSUInteger j = 0; j < strengths.count; j++) stop(y0 + [locs[j] doubleValue] * tls[i].size.height, 1 - [strengths[j] doubleValue]);
        if (i == 0) stop(y0 + tls[i].size.height, 1);
    }
    stop(height, 1);
    c.scroll.wantsLayer = YES;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    CAGradientLayer *mask = (CAGradientLayer *)c.scroll.layer.mask;
    if (![mask isKindOfClass:CAGradientLayer.class]) { mask = [CAGradientLayer layer]; mask.startPoint = CGPointMake(0.5, 1); mask.endPoint = CGPointMake(0.5, 0); c.scroll.layer.mask = mask; }
    mask.frame = c.scroll.bounds;
    mask.colors = colors;
    mask.locations = locations;
    [CATransaction commit];
}

// Re-blurs the strips under the bands for the current scroll position, in the same pass as the scroll
// itself (the clip view's bounds notification), with no animation, only for strips whose content or place
// changed, into buffers that are kept.
static void frostRefresh(FSHController *c) {
    if (!c.built || !c.bandView) return;
    CFAbsoluteTime t0 = CFAbsoluteTimeGetCurrent();
    NSClipView *clip = c.scroll.contentView;
    struct { NSView *view; BOOL shown; NSRect tl; } bands[2] = {
        {c.bandView, c.topShown, c.topTL}, {c.bottomBandView, c.bottomShown, c.bottomTL}};
    int refreshed = 0;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    for (int i = 0; i < 2; i++) {
        if (!bands[i].shown || NSHeight(bands[i].tl) < 2) continue;
        NSRect tl = bands[i].tl;
        CGFloat offset = [c offset];
        NSString *key = [NSString stringWithFormat:@"%.2f|%ld|%@", offset, (long)c.contentVersion, NSStringFromRect(tl)];
        if ([key isEqualToString:c.frostKeys[i]]) continue;
        NSRect text = NSMakeRect(tl.origin.x - c.scrollTL.x + clip.bounds.origin.x, offset + (tl.origin.y - c.scrollTL.y), tl.size.width, tl.size.height);
        NSBitmapImageRep *rep = c.frostReps[i];
        if (![rep isKindOfClass:NSBitmapImageRep.class] || NSWidth([c.frostRects[i] rectValue]) != NSWidth(text) || NSHeight([c.frostRects[i] rectValue]) != NSHeight(text)) {
            rep = [c.text bitmapImageRepForCachingDisplayInRect:text];
            c.frostReps[i] = rep;
            c.frostRects[i] = [NSValue valueWithRect:text];
        }
        if (![rep isKindOfClass:NSBitmapImageRep.class]) continue;
        memset(rep.bitmapData, 0, rep.bytesPerRow * rep.pixelsHigh);
        [c.text cacheDisplayInRect:text toBitmapImageRep:rep];
        CGImageRef image = frostImage(rep, i);
        CALayer *blurred = bands[i].view.layer.sublayers.firstObject;
        blurred.contents = (__bridge id)image;
        if (image) CGImageRelease(image);
        c.frostKeys[i] = key;
        c.frostOffsets[i] = @(offset);
        refreshed++;
    }
    [CATransaction commit];
    if (refreshed && c.test) {
        double ms = (CFAbsoluteTimeGetCurrent() - t0) * 1000;
        c.frostCount++;
        c.frostTotal += ms;
        c.frostMax = MAX(c.frostMax, ms);
    }
}

static void applyBand(FSHController *c, const FSHFrame *f, CGFloat scale, NSView *host) {
    if (!c.chipLayer) return;
    if (!c.bandView) { c.bandView = makeBandView(c, host); c.bottomBandView = makeBandView(c, host); }
    fillBand(c, c.bandView, &f->band, scale, host, YES);
    fillBand(c, c.bottomBandView, &f->bottom_band, scale, host, NO);
    updateHistoryMask(c);
    if (f->hidden) { c.bandView.hidden = YES; c.bottomBandView.hidden = YES; }
}

static NSButton *symbolButton(NSString *symbol, NSString *tip, id target, SEL action, NSInteger tag) {
    NSButton *b = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:symbol accessibilityDescription:tip] target:target action:action];
    b.bordered = NO;
    b.tag = tag;
    b.toolTip = tip;
    return b;
}

// The hint row under the composer (close, text, keyboard), above the history.
static void applyHint(FSHController *c, const FSHFrame *f, CGFloat scale) {
    if (!c.chipLayer) return;
    const FSHHint *k = &f->hint;
    if (!c.hintView) {
        NSView *row = [[FSHPass alloc] initWithFrame:NSZeroRect];
        c.hintLabel = label([NSFont systemFontOfSize:11]);
        c.hintClose = symbolButton(@"xmark", @"Ocultar las sugerencias de atajos", c, @selector(hintPressed:), 4);
        c.hintKeys = symbolButton(@"keyboard", @"Todos los atajos", c, @selector(hintPressed:), 5);
        for (NSView *v in @[c.hintLabel, c.hintClose, c.hintKeys]) [row addSubview:v];
        [c.chipLayer addSubview:row];
        c.hintView = row;
    }
    c.hintView.hidden = !k->shown || f->hidden;
    if (!k->shown) return;
    NSRect row = NSMakeRect(k->row[0] * scale, k->row[1] * scale, k->row[2] * scale, k->row[3] * scale);
    c.hintView.frame = row;
    NSRect x = NSMakeRect(k->close[0] * scale - row.origin.x, k->close[1] * scale - row.origin.y, k->close[2] * scale, k->close[3] * scale);
    NSRect kb = NSMakeRect(k->keys[0] * scale - row.origin.x, k->keys[1] * scale - row.origin.y, k->keys[2] * scale, k->keys[3] * scale);
    c.hintClose.frame = x;
    c.hintKeys.frame = kb;
    NSColor *dim = color(k->color);
    c.hintClose.contentTintColor = dim;
    c.hintKeys.contentTintColor = dim;
    c.hintLabel.stringValue = str(k->text);
    c.hintLabel.textColor = dim;
    CGFloat h = ceil(c.hintLabel.intrinsicContentSize.height);
    c.hintLabel.frame = NSMakeRect(NSMaxX(x) + 6, (NSHeight(row) - h) / 2, MAX(NSMinX(kb) - NSMaxX(x) - 12, 0), h);
}

// Toasts at the window's bottom right, clear of the composer: glass, with copy and close on errors.
static void applyToasts(FSHController *c, const FSHFrame *f, CGFloat scale, NSView *host) {
    if (!c.chipLayer) return;
    if (@available(macOS 26.0, *)); else return;
    NSMutableString *sig = [NSMutableString stringWithFormat:@"%zu;%.0f;%.0f;", f->toast_count, f->toast_bottom, NSWidth(host.bounds)];
    for (size_t i = 0; i < f->toast_count; i++) [sig appendFormat:@"%d:%@;", f->toasts[i].error, str(f->toasts[i].text)];
    if ([sig isEqualToString:c.toastSignature]) return;
    c.toastSignature = sig;
    [c.toastView removeFromSuperview];
    c.toastView = nil;
    if (!f->toast_count) return;
    NSView *stack = [[FSHPass alloc] initWithFrame:host.bounds];
    CGFloat right = NSWidth(host.bounds) - 20 * scale, y = NSHeight(host.bounds) - f->toast_bottom * scale;
    for (size_t i = f->toast_count; i-- > 0;) {
        BOOL error = f->toasts[i].error;
        NSTextField *text = label([NSFont systemFontOfSize:13.5 weight:NSFontWeightMedium]);
        text.stringValue = str(f->toasts[i].text);
        text.lineBreakMode = NSLineBreakByWordWrapping;
        text.maximumNumberOfLines = 0;
        text.preferredMaxLayoutWidth = MIN(MAX(NSWidth(host.bounds) - 150 * scale, 80), 360 * scale);
        NSSize ts = [text sizeThatFits:NSMakeSize(text.preferredMaxLayoutWidth, CGFLOAT_MAX)];
        CGFloat buttons = error ? 2 * 26 + 12 : 0;
        CGFloat w = 14 + 16 + 8 + ceil(ts.width) + (error ? 10 + buttons : 0) + 14;
        CGFloat h = MAX(ceil(ts.height), 26) + 20;
        NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:NSMakeRect(right - w, y - h, w, h)];
        glass.cornerRadius = 12;
        NSView *body = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, w, h)];
        NSImageView *icon = [NSImageView imageViewWithImage:[NSImage imageWithSystemSymbolName:error ? @"exclamationmark.circle" : @"checkmark.circle" accessibilityDescription:nil]];
        icon.contentTintColor = error ? NSColor.systemRedColor : NSColor.controlAccentColor;
        icon.frame = NSMakeRect(14, (h - 16) / 2, 16, 16);
        text.textColor = NSColor.labelColor;
        text.frame = NSMakeRect(14 + 16 + 8, (h - ts.height) / 2, ceil(ts.width), ts.height);
        [body addSubview:icon];
        [body addSubview:text];
        if (error) {
            NSButton *copy = symbolButton(@"doc.on.doc", @"Copiar este mensaje", c, @selector(toastPressed:), 3000 + (NSInteger)i);
            NSButton *close = symbolButton(@"xmark", @"Descartar", c, @selector(toastPressed:), 2000 + (NSInteger)i);
            copy.frame = NSMakeRect(w - 14 - 2 * 26 - 12, (h - 26) / 2, 26, 26);
            close.frame = NSMakeRect(w - 14 - 26, (h - 26) / 2, 26, 26);
            [body addSubview:copy];
            [body addSubview:close];
        }
        glass.contentView = body;
        [stack addSubview:glass];
        y -= h + 8;
    }
    [c.chipLayer addSubview:stack];
    c.toastView = stack;
}

bool fs_history(void *view, const FSHFrame *f, FSHState *out, FSHNotify notify) {
    NSView *host = (__bridge NSView *)view;
    NSWindow *window = host.window;
    FSHController *c = controllerFor(host, f && window, notify);
    if (out) memset(out, 0, sizeof *out);
    if (!c) return false;
    c.notify = notify;
    if (!f || !window) { c.scroll.hidden = YES; report(c, out); return true; }
    CGFloat backing = window.backingScaleFactor, scale = f->ppp / backing;
    // The history runs down to the bottom of the composer's capsule, wherever the capsule is: AppKit
    // knows its glass, so this does not depend on what egui measured. The bottom band follows it.
    FSHFrame local = *f;
    for (NSView *v in host.subviews) {
        if (![NSStringFromClass(v.class) isEqualToString:@"FSComposerGlass"] || v.hidden || NSHeight(v.frame) < 1) continue;
        CGFloat glassTop = host.isFlipped ? NSMinY(v.frame) : NSHeight(host.bounds) - NSMaxY(v.frame);
        CGFloat glassBottom = glassTop + NSHeight(v.frame);
        CGFloat messagesEnd = (f->y + f->h - f->inset_bottom) * scale;
        CGFloat bottom = MAX(glassBottom, messagesEnd);
        local.h = (bottom / scale) - f->y;
        local.inset_bottom = (bottom - messagesEnd) / scale;
        local.bottom_band.shown = 1;
        local.bottom_band.rect[0] = f->x;
        local.bottom_band.rect[2] = f->w;
        local.bottom_band.rect[1] = glassTop / scale - 24;
        local.bottom_band.rect[3] = (glassBottom - glassTop) / scale + 24;
        local.bottom_band.ease = 24;
        break;
    }
    f = &local;
    c.scrollTL = NSMakePoint(f->x * scale, f->y * scale);
    NSRect rect = NSMakeRect(f->x * scale, f->y * scale, f->w * scale, f->h * scale);
    if (!host.isFlipped) rect.origin.y = NSHeight(host.bounds) - NSMaxY(rect);
    c.scroll.hidden = f->hidden;
    c.bubbleIn = color(f->bubble_in);
    c.bubbleOut = color(f->bubble_out);
    c.pill = color(f->pill);
    c.textColor = color(f->text);
    c.dimColor = color(f->dim);
    c.pillText = color(f->pill_text);
    // Under the header's and the composer's glass, so the system blurs what passes below them.
    NSView *lowest = host.subviews.firstObject;
    if (lowest != c.scroll) [host addSubview:c.scroll positioned:NSWindowBelow relativeTo:lowest];
    NSEdgeInsets insets = NSEdgeInsetsMake(f->inset_top * scale, 0, f->inset_bottom * scale, 0);
    BOOL pinned = c.atBottom;
    if (insets.top != c.scroll.contentInsets.top || insets.bottom != c.scroll.contentInsets.bottom) {
        c.scroll.contentInsets = insets;
        if (c.built && pinned) [c scrollToBottom];
    }
    CFAbsoluteTime t0 = CFAbsoluteTimeGetCurrent();
    if (!NSEqualRects(c.scroll.frame, rect)) {
        BOOL bottom = c.atBottom;
        c.scroll.frame = rect;
        [c.scroll tile];
        CGFloat w = c.scroll.contentSize.width;
        BOOL changed = c.built && fabs(w - c.width) >= 1;
        c.width = c.built ? c.width : w;
        if (changed) {
            c.width = w;
            [c rewrap];
            if (c.test) hlog([NSString stringWithFormat:@"rewrap for width %.0f: %.1f ms", w, (CFAbsoluteTimeGetCurrent() - t0) * 1000]);
        }
        if (bottom && c.built) [c scrollToBottom];
    }
    if (f->reset || (!c.built && f->append_count)) {
        c.width = c.scroll.contentSize.width;
        [c.styles removeAllObjects];
        t0 = CFAbsoluteTimeGetCurrent();
        NSInteger day = NSIntegerMin;
        NSAttributedString *all = [c build:f->append count:f->append_count after:&day];
        double buildMs = (CFAbsoluteTimeGetCurrent() - t0) * 1000;
        [c.storage setAttributedString:all];
        c.lastDay = day;
        c.firstDay = f->append_count ? [c dayOf:f->append[0].ts] : NSIntegerMin;
        c.messages = f->append_count;
        c.built = YES;
        c.atBottom = YES;
        t0 = CFAbsoluteTimeGetCurrent();
        [c scrollToBottom];
        // FS_WHATS_NATIVE_HISTORY_SPIKE_SCROLL=<points>: start that far above the bottom, to see messages pass under the bands.
        const char *up = getenv("FS_WHATS_NATIVE_HISTORY_SPIKE_SCROLL");
        if (up) { [c scrollTo:[c maxOffset] - atof(up)]; c.atBottom = NO; }
        if (c.test) {
            hlog([NSString stringWithFormat:@"%zu messages: build %.1f ms, layout at bottom %.1f ms, %lu chars", f->append_count, buildMs, (CFAbsoluteTimeGetCurrent() - t0) * 1000, (unsigned long)c.storage.length]);
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.8 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{ selfTest(c); });
        }
    } else if (f->append_count) {
        NSInteger day = c.lastDay;
        BOOL bottom = c.atBottom;
        [c.storage appendAttributedString:[c build:f->append count:f->append_count after:&day]];
        c.lastDay = day;
        c.messages += f->append_count;
        if (bottom) [c scrollToBottom];
    }
    if (f->prepend_count) {
        t0 = CFAbsoluteTimeGetCurrent();
        CGFloat y;
        NSUInteger startBefore = [c anchorChar:&y];
        NSString *textBefore = c.test ? [c preview:startBefore] : @"";
        [c prepend:f->prepend count:f->prepend_count];
        if (c.test)
            hlog([NSString stringWithFormat:@"prepend %zu messages: %.1f ms; anchor row moved %.2f pt in the viewport",
                  f->prepend_count, (CFAbsoluteTimeGetCurrent() - t0) * 1000, c.lastDrift]);
        if (c.test) hlog([NSString stringWithFormat:@"prepend anchor row before %@ after %@ (same row: %d)", [textBefore stringByReplacingOccurrencesOfString:@"\n" withString:@"|"], [[c preview:[c anchorChar:&y]] stringByReplacingOccurrencesOfString:@"\n" withString:@"|"], [textBefore isEqualToString:[c preview:[c anchorChar:&y]]]]);
    }
    if (f->append_count || f->prepend_count || f->reset) { c.contentVersion++; [c scheduleFrost]; }
    applyChip(c, f, scale, host);
    applyBand(c, f, scale, host);
    applyHint(c, f, scale);
    applyToasts(c, f, scale, host);
    report(c, out);
    return true;
}

void fs_history_remove(void *view) {
    NSView *host = (__bridge NSView *)view;
    FSHController *c = objc_getAssociatedObject(host, &historyKey);
    if (!c) return;
    [NSNotificationCenter.defaultCenter removeObserver:c];
    c.notify = NULL;
    [c.scroll removeFromSuperview];
    objc_setAssociatedObject(host, &historyKey, nil, OBJC_ASSOCIATION_ASSIGN);
}
