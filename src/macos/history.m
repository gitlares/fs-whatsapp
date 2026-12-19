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
typedef struct {
    uint64_t key;
    uint8_t kind, own, tick, flags;
    int64_t ts;
    FSHStr text, name, quote, reactions, footer, header;
    uint8_t name_rgba[4];
} FSHItem;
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
typedef struct { FSHStr label; uint8_t separator, enabled; } FSHMenuItem;
typedef struct {
    double x, y, w, h, ppp, inset_top, inset_bottom;
    uint8_t hidden;
    FSHChip chip;
    FSHBand band, bottom_band;
    FSHHint hint;
    const FSHToast *toasts; size_t toast_count; double toast_bottom;
    uint8_t mode;
    const FSHItem *items; size_t item_count;
    uint8_t scroll_bottom; uint64_t scroll_key; int8_t page;
    uint8_t background[4], bubble_in[4], bubble_out[4], text[4], dim[4], pill[4], pill_text[4];
} FSHFrame;
typedef struct {
    double offset, max_offset;
    int64_t messages;
    uint8_t at_bottom, exists;
    uint64_t top_key, bottom_key;
} FSHState;
typedef void (*FSHNotify)(int32_t kind, int64_t value);

enum { kMessageIn = 1, kMessageOut = 2, kSeparator = 3 };
static NSString *const kKind = @"FSHKind";
static NSString *const kKey = @"FSHKey";
static NSString *const kHeader = @"FSHHeader";
static NSString *const kBody = @"FSHBody";
static const CGFloat kMargin = 12, kPadH = 12, kPadV = 6, kRadius = 16;

static NSColor *color(const uint8_t c[4]) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:c[3] / 255.0];
}
static NSString *str(FSHStr s) {
    if (!s.ptr) return @"";
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}
static void hlog(NSString *line) { fprintf(stderr, "history: %s\n", line.UTF8String); }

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
@property NSInteger messages;
@property BOOL edgeTop, edgeBottom, driving, resizing;
@property NSColor *bubbleIn, *bubbleOut, *pill, *textColor, *dimColor, *pillText;
@property NSFont *bodyFont, *timeFont, *separatorFont;
@property NSMutableDictionary<NSNumber *, NSParagraphStyle *> *styles;
@property NSCalendar *calendar;
@property NSDateFormatter *timeFormat, *dayFormat;
- (void)hoverAt:(NSPoint)point;
- (NSNumber *)rowKeyBesideBubbleAt:(NSPoint)point;
- (NSNumber *)rowKeyAt:(NSPoint)point;
@property NSPoint menuPoint;
@property NSInteger chosen;
- (void)rowKeyAction:(int)kind key:(NSNumber *)key;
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
@property uint64_t hoverKey;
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
// A double click on the strip beside a bubble replies to it, as in egui; on the text it selects the word.
- (void)mouseDown:(NSEvent *)event {
    if (event.clickCount == 2) {
        NSNumber *key = [self.owner rowKeyBesideBubbleAt:[self convertPoint:event.locationInWindow fromView:nil]];
        if (key) { [self.owner rowKeyAction:10 key:key]; return; }
    }
    [super mouseDown:event];
}

// Copy: the selected message text only; across messages, one line each with the phone's
// "[time, date] Name: " header (what transcript::refine gives egui's selection).
- (BOOL)writeSelectionToPasteboard:(NSPasteboard *)pb types:(NSArray<NSPasteboardType> *)types {
    NSRange sel = self.selectedRange;
    if (!sel.length || ![types containsObject:NSPasteboardTypeString]) return [super writeSelectionToPasteboard:pb types:types];
    NSString *string = self.textStorage.string;
    NSMutableArray<NSString *> *lines = [NSMutableArray new], *bodies = [NSMutableArray new];
    NSUInteger at = sel.location;
    while (at < NSMaxRange(sel) && at < string.length) {
        NSUInteger start, next;
        [string getParagraphStart:&start end:&next contentsEnd:NULL forRange:NSMakeRange(at, 0)];
        at = MAX(next, at + 1);
        NSRange part = NSIntersectionRange(NSMakeRange(start, next - start), sel);
        if (!part.length) continue;
        NSMutableString *body = [NSMutableString new];
        [self.textStorage enumerateAttribute:kBody inRange:part options:0 usingBlock:^(id value, NSRange range, BOOL *stop __unused) {
            if (value) [body appendString:[string substringWithRange:range]];
        }];
        if (!body.length) continue;
        [bodies addObject:body];
        [lines addObject:[[self.textStorage attribute:kHeader atIndex:start effectiveRange:NULL] ?: @"" stringByAppendingString:body]];
    }
    if (!bodies.count) return [super writeSelectionToPasteboard:pb types:types];
    NSString *out = bodies.count == 1 ? bodies[0] : [lines componentsJoinedByString:@"\n"];
    [pb declareTypes:@[NSPasteboardTypeString] owner:nil];
    return [pb setString:out forType:NSPasteboardTypeString];
}

// A right click asks Rust for the message's menu; the menu itself is AppKit's and pops after the frame.
- (void)rightMouseDown:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    NSNumber *key = [self.owner rowKeyAt:p];
    if (!key) { [super rightMouseDown:event]; return; }
    self.owner.menuPoint = p;
    [self.owner rowKeyAction:9 key:key];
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
        _test = getenv("FS_WHATS_NATIVE_HISTORY_TEST") != NULL;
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

static NSString *const kLineBreak = @" ";

// One row's paragraph, newline included: a message shrink-wrapped to the current width, or a centred pill.
- (NSAttributedString *)message:(const FSHItem *)item {
    NSMutableAttributedString *p = [NSMutableAttributedString new];
    int kind = item->own ? kMessageOut : kMessageIn;
    if (item->kind != 0) {
        NSMutableParagraphStyle *style = [NSMutableParagraphStyle new];
        style.alignment = NSTextAlignmentCenter;
        style.paragraphSpacingBefore = 22;
        style.paragraphSpacing = 4;
        NSMutableDictionary *a = [[self attrs:kSeparator font:self.separatorFont color:self.pillText] mutableCopy];
        a[NSParagraphStyleAttributeName] = style;
        a[kKey] = @(item->key);
        [p appendAttributedString:[[NSAttributedString alloc] initWithString:[str(item->text) stringByAppendingString:@"\n"] attributes:a]];
        return p;
    }
    NSDictionary *plain = [self attrs:kind font:self.bodyFont color:self.textColor];
    if (item->name.len) {
        NSMutableDictionary *a = [[self attrs:kind font:[NSFont systemFontOfSize:12 weight:NSFontWeightSemibold] color:color(item->name_rgba)] mutableCopy];
        [p appendAttributedString:[[NSAttributedString alloc] initWithString:[str(item->name) stringByAppendingString:kLineBreak] attributes:a]];
    }
    if (item->quote.len) {
        NSDictionary *a = [self attrs:kind font:[NSFont systemFontOfSize:12] color:self.dimColor];
        [p appendAttributedString:[[NSAttributedString alloc] initWithString:[[@"▎ " stringByAppendingString:str(item->quote)] stringByAppendingString:kLineBreak] attributes:a]];
    }
    NSMutableDictionary *body = [plain mutableCopy];
    body[kBody] = @YES;
    [p appendAttributedString:[[NSAttributedString alloc] initWithString:str(item->text) attributes:body]];
    NSMutableString *footer = [NSMutableString stringWithString:@"  "];
    if (item->flags & 2) [footer appendString:@"★ "];
    [footer appendString:[str(item->footer) stringByReplacingOccurrencesOfString:@" " withString:@"\u00a0"]];
    [p appendAttributedString:[[NSAttributedString alloc] initWithString:footer attributes:[self attrs:kind font:self.timeFont color:self.dimColor]]];
    if (item->own && item->tick) {
        NSString *glyphs[] = {@"", @"\u00a0\u25f7", @"\u00a0\u2713", @"\u00a0\u2713\u2713", @"\u00a0\u2713\u2713", @"\u00a0!"};
        NSColor *tint = item->tick == 4 ? NSColor.systemBlueColor : item->tick == 5 ? NSColor.systemRedColor : self.dimColor;
        [p appendAttributedString:[[NSAttributedString alloc] initWithString:glyphs[item->tick] attributes:[self attrs:kind font:self.timeFont color:tint]]];
    }
    if (item->reactions.len) {
        NSDictionary *a = [self attrs:kind font:[NSFont systemFontOfSize:13] color:self.textColor];
        [p appendAttributedString:[[NSAttributedString alloc] initWithString:[kLineBreak stringByAppendingString:str(item->reactions)] attributes:a]];
    }
    [self restyle:p kind:kind];
    NSParagraphStyle *style = [p attribute:NSParagraphStyleAttributeName atIndex:0 effectiveRange:NULL];
    [p appendAttributedString:[[NSAttributedString alloc] initWithString:@"\n"
                                                              attributes:@{NSFontAttributeName: self.bodyFont, kKind: @(kind), NSParagraphStyleAttributeName: style}]];
    [p addAttribute:kKey value:@(item->key) range:NSMakeRange(0, p.length)];
    [p addAttribute:kHeader value:str(item->header) range:NSMakeRange(0, p.length)];
    return p;
}

// Rows oldest first.
- (NSAttributedString *)build:(const FSHItem *)items count:(size_t)count {
    NSMutableAttributedString *out = [NSMutableAttributedString new];
    for (size_t i = 0; i < count; i++) [out appendAttributedString:[self message:&items[i]]];
    return out;
}

// The row under `start`'s paragraph, by key, and the paragraph that holds a key.
- (NSNumber *)keyAtChar:(NSUInteger)ch {
    if (ch >= self.storage.length) return nil;
    return [self.storage attribute:kKey atIndex:ch effectiveRange:NULL];
}
- (NSInteger)startOfKey:(NSNumber *)key {
    NSString *s = self.storage.string;
    NSUInteger at = 0;
    while (at < s.length) {
        NSUInteger next;
        [s getParagraphStart:NULL end:&next contentsEnd:NULL forRange:NSMakeRange(at, 0)];
        if ([[self.storage attribute:kKey atIndex:at effectiveRange:NULL] isEqual:key]) return (NSInteger)at;
        at = next;
    }
    return -1;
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

// Older rows above the first one, keeping what the reader sees where it is.
- (void)prepend:(const FSHItem *)items count:(size_t)count {
    if (!count) return;
    BOOL wasBottom = self.atBottom;
    self.programmatic = YES;
    CGFloat before = 0;
    NSUInteger anchor = [self anchorChar:&before];
    NSAttributedString *chunk = [self build:items count:count];
    [self.storage insertAttributedString:chunk atIndex:0];
    self.messages += count;
    NSUInteger moved = anchor + chunk.length;
    [self.layout ensureLayoutForCharacterRange:NSMakeRange(0, MIN(moved + 1, self.storage.length))];
    [self.text sizeToFit];
    if (!wasBottom) [self scrollTo:NSMinY([self lineOfChar:moved]) + self.text.textContainerOrigin.y - before];
    CGFloat after;
    [self anchorChar:&after];
    self.lastDrift = after - before;
    self.askedOlder = NO;
    self.programmatic = NO;
    self.atBottom = wasBottom;
}

// Replaces every row, keeping the reader's place by the key of the row at the top of the view.
- (void)resetItems:(const FSHItem *)items count:(size_t)count {
    BOOL bottom = self.atBottom || !self.built;
    CGFloat y = 0;
    NSNumber *anchorKey = nil;
    if (!bottom && self.storage.length) {
        NSUInteger anchor = [self anchorChar:&y];
        anchorKey = [self keyAtChar:anchor];
    }
    self.programmatic = YES;
    [self.styles removeAllObjects];
    self.width = self.scroll.contentSize.width;
    [self.storage setAttributedString:[self build:items count:count]];
    self.messages = count;
    self.built = YES;
    self.contentVersion++;
    NSInteger start = anchorKey ? [self startOfKey:anchorKey] : -1;
    if (start >= 0) {
        [self.layout ensureLayoutForCharacterRange:NSMakeRange(0, MIN((NSUInteger)start + 1, self.storage.length))];
        [self.text sizeToFit];
        [self scrollTo:NSMinY([self lineOfChar:start]) + self.text.textContainerOrigin.y - y];
        self.atBottom = NO;
    } else {
        [self scrollToBottom];
        self.atBottom = YES;
    }
    self.programmatic = NO;
    self.askedOlder = NO;
    self.edgeTop = NO;
    self.edgeBottom = NO;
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
    if (was != self.atBottom && self.notify) self.notify(self.atBottom ? 12 : 11, 0);
    if (self.test && was != self.atBottom) hlog([NSString stringWithFormat:@"at_bottom %d -> %d (offset %.1f max %.1f height %.1f)", was, self.atBottom, [self offset], [self maxOffset], NSHeight(self.text.frame)]);
    // Near an edge of the rows held: the window around the reader is asked to move (once per approach).
    CGFloat nearTop = [self offset] - [self minOffset], nearBottom = [self maxOffset] - [self offset];
    CGFloat y;
    // The edge events carry the row at the top (or at the bottom) now, since the reader may move on before the next frame.
    if (nearTop < 3000 && !self.edgeTop && self.notify) {
        self.edgeTop = YES;
        self.notify(13, (int64_t)[[self keyAtChar:[self anchorChar:&y]] unsignedLongLongValue]);
    }
    if (nearTop > 4500) self.edgeTop = NO;
    if (nearBottom < 3000 && !self.edgeBottom && self.notify) {
        self.edgeBottom = YES;
        CGFloat bottom = [self offset] + NSHeight(self.scroll.contentView.bounds) - self.scroll.contentInsets.bottom - self.text.textContainerOrigin.y - 1;
        NSUInteger glyph = [self.layout glyphIndexForPoint:NSMakePoint(self.width / 2, MAX(bottom, 0)) inTextContainer:self.text.textContainer fractionOfDistanceThroughGlyph:NULL];
        NSUInteger ch = [self.layout characterIndexForGlyphAtIndex:MIN(glyph, MAX(self.layout.numberOfGlyphs, 1) - 1)];
        self.notify(14, (int64_t)[[self keyAtChar:MIN(ch, self.storage.length - 1)] unsignedLongLongValue]);
    }
    if (nearBottom > 4500) self.edgeBottom = NO;
}

// Estimated heights settle as layout reaches new text; a view pinned to the bottom stays there.
- (void)framed:(NSNotification *)n {
    frostRefresh(self);
    self.lastHeight = NSHeight(self.text.frame);
    if (self.atBottom && !self.programmatic) [self scrollTo:[self maxOffset]];
}

// The key of the message whose row is at this height but whose bubble is not under the pointer.
- (NSNumber *)rowKeyBesideBubbleAt:(NSPoint)point {
    if (!self.storage.length) return nil;
    NSPoint origin = self.text.textContainerOrigin;
    CGFloat fraction;
    NSUInteger glyph = [self.layout glyphIndexForPoint:NSMakePoint(self.width / 2, point.y - origin.y) inTextContainer:self.text.textContainer fractionOfDistanceThroughGlyph:&fraction];
    NSUInteger ch = [self.layout characterIndexForGlyphAtIndex:MIN(glyph, MAX(self.layout.numberOfGlyphs, 1) - 1)];
    NSUInteger start, contents;
    [self.storage.string getParagraphStart:&start end:NULL contentsEnd:&contents forRange:NSMakeRange(MIN(ch, self.storage.length - 1), 0)];
    NSNumber *kind = [self.storage attribute:kKind atIndex:start effectiveRange:NULL];
    if (!kind || kind.intValue == kSeparator || contents <= start) return nil;
    NSRange g = [self.layout glyphRangeForCharacterRange:NSMakeRange(start, contents - start) actualCharacterRange:NULL];
    __block NSRect used = NSZeroRect; __block BOOL any = NO;
    [self.layout enumerateLineFragmentsForGlyphRange:g usingBlock:^(NSRect r __unused, NSRect u, NSTextContainer *t __unused, NSRange rr __unused, BOOL *stop __unused) {
        used = any ? NSUnionRect(used, u) : u; any = YES;
    }];
    if (!any) return nil;
    NSRect bubble = NSInsetRect(NSOffsetRect(used, origin.x, origin.y), -kPadH, -kPadV);
    if (point.y < NSMinY(bubble) || point.y > NSMaxY(bubble) || NSPointInRect(point, bubble)) return nil;
    return [self.storage attribute:kKey atIndex:start effectiveRange:NULL];
}

// The message whose bubble is under the point.
- (NSNumber *)rowKeyAt:(NSPoint)point {
    if (!self.storage.length) return nil;
    NSPoint origin = self.text.textContainerOrigin;
    CGFloat fraction;
    NSUInteger glyph = [self.layout glyphIndexForPoint:NSMakePoint(point.x - origin.x, point.y - origin.y) inTextContainer:self.text.textContainer fractionOfDistanceThroughGlyph:&fraction];
    NSUInteger ch = [self.layout characterIndexForGlyphAtIndex:MIN(glyph, MAX(self.layout.numberOfGlyphs, 1) - 1)];
    NSUInteger start, contents;
    [self.storage.string getParagraphStart:&start end:NULL contentsEnd:&contents forRange:NSMakeRange(MIN(ch, self.storage.length - 1), 0)];
    NSNumber *kind = [self.storage attribute:kKind atIndex:start effectiveRange:NULL];
    if (!kind || kind.intValue == kSeparator || contents <= start) return nil;
    NSRange g = [self.layout glyphRangeForCharacterRange:NSMakeRange(start, contents - start) actualCharacterRange:NULL];
    __block NSRect used = NSZeroRect; __block BOOL any = NO;
    [self.layout enumerateLineFragmentsForGlyphRange:g usingBlock:^(NSRect r __unused, NSRect u, NSTextContainer *t __unused, NSRange rr __unused, BOOL *stop __unused) {
        used = any ? NSUnionRect(used, u) : u; any = YES;
    }];
    if (!any || !NSPointInRect(point, NSInsetRect(NSOffsetRect(used, origin.x, origin.y), -kPadH, -kPadV))) return nil;
    return [self.storage attribute:kKey atIndex:start effectiveRange:NULL];
}

- (void)menuChosen:(NSMenuItem *)item { self.chosen = item.tag; }

- (void)rowKeyAction:(int)kind key:(NSNumber *)key {
    if (self.notify) self.notify(kind, (int64_t)key.unsignedLongLongValue);
}

- (void)hintPressed:(NSButton *)b { if (self.notify) self.notify((int32_t)b.tag, 0); }
- (void)toastPressed:(NSButton *)b { if (self.notify) self.notify((int32_t)(b.tag / 1000), b.tag % 1000); }
- (void)hoverPressed:(NSButton *)b { if (self.notify) self.notify((int32_t)b.tag, (int64_t)self.hoverKey); }

- (void)hideHover {
    if (@available(macOS 26.0, *)) self.hoverBar.hidden = YES;
    self.hoverKey = 0;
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
    self.hoverKey = [[self.storage attribute:kKey atIndex:start effectiveRange:NULL] unsignedLongLongValue];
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
    c.layout.allowsNonContiguousLayout = NO;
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
    if (c.storage.length && c.built) {
        CGFloat y;
        out->top_key = [[c keyAtChar:[c anchorChar:&y]] unsignedLongLongValue];
        // The row at the bottom edge of what the reader sees (above the composer's inset).
        CGFloat bottom = [c offset] + NSHeight(c.scroll.contentView.bounds) - c.scroll.contentInsets.bottom - c.text.textContainerOrigin.y - 1;
        NSUInteger glyph = [c.layout glyphIndexForPoint:NSMakePoint(c.width / 2, MAX(bottom, 0)) inTextContainer:c.text.textContainer fractionOfDistanceThroughGlyph:NULL];
        NSUInteger ch = [c.layout characterIndexForGlyphAtIndex:MIN(glyph, MAX(c.layout.numberOfGlyphs, 1) - 1)];
        out->bottom_key = [[c keyAtChar:MIN(ch, c.storage.length - 1)] unsignedLongLongValue];
    }
}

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
    if (!c.built || !c.bandView || c.resizing) return;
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
    if (!f || !window) {
        c.scroll.hidden = YES;
        c.chipLayer.hidden = YES;
        c.bandView.hidden = YES;
        c.bottomBandView.hidden = YES;
        report(c, out);
        return true;
    }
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
    c.chipLayer.hidden = f->hidden;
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
        // The frost is redrawn once the rows are re-wrapped, not for the stale layout in between.
        c.resizing = YES;
        c.scroll.frame = rect;
        [c.scroll tile];
        CFAbsoluteTime framed = CFAbsoluteTimeGetCurrent();
        CGFloat w = c.scroll.contentSize.width;
        BOOL changed = c.built && fabs(w - c.width) >= 1;
        c.width = c.built ? c.width : w;
        if (changed) {
            c.width = w;
            [c rewrap];
            c.resizing = NO;
            if (c.test) hlog([NSString stringWithFormat:@"rewrap for width %.0f: frame %.1f ms, re-wrap %.1f ms", w, (framed - t0) * 1000, (CFAbsoluteTimeGetCurrent() - framed) * 1000]);
        }
        c.resizing = NO;
        c.contentVersion++;
        [c scheduleFrost];
        if (bottom && c.built) [c scrollToBottom];
    }
    // The rows: nothing new, an addition at an end, or a rebuild that keeps the reader's place.
    if (f->mode == 1 || (!c.built && f->item_count)) {
        t0 = CFAbsoluteTimeGetCurrent();
        [c resetItems:f->items count:f->item_count];
        if (c.test) hlog([NSString stringWithFormat:@"%zu rows: build and layout %.1f ms, %lu chars", f->item_count, (CFAbsoluteTimeGetCurrent() - t0) * 1000, (unsigned long)c.storage.length]);
        c.contentVersion++;
    } else if (f->mode == 2 && f->item_count) {
        BOOL bottom = c.atBottom;
        // A message of ours always brings the view to the end.
        for (size_t i = 0; i < f->item_count; i++) if (f->items[i].own && f->items[i].kind == 0) bottom = YES;
        [c.storage appendAttributedString:[c build:f->items count:f->item_count]];
        c.messages += f->item_count;
        c.contentVersion++;
        if (bottom) { [c scrollToBottom]; c.atBottom = YES; }
    } else if (f->mode == 3 && f->item_count) {
        [c prepend:f->items count:f->item_count];
        c.contentVersion++;
    }
    // Scroll requests from the screen (a jump to a message, the end, a page), as egui's list honours them.
    if (f->scroll_bottom) {
        [c scrollToBottom];
        c.atBottom = YES;
    } else if (f->scroll_key) {
        NSInteger start = [c startOfKey:@(f->scroll_key)];
        if (start >= 0) {
            c.programmatic = YES;
            [c.layout ensureLayoutForCharacterRange:NSMakeRange(0, MIN((NSUInteger)start + 1, c.storage.length))];
            [c.text sizeToFit];
            [c scrollTo:NSMinY([c lineOfChar:start]) + c.text.textContainerOrigin.y - c.scroll.contentInsets.top - 8];
            c.programmatic = NO;
            c.atBottom = [c offset] >= [c maxOffset] - 4;
        }
    } else if (f->page) {
        CGFloat page = NSHeight(c.scroll.contentView.bounds) * 0.9;
        CGFloat target = f->page == -2 ? [c minOffset] : f->page == 2 ? [c maxOffset] : [c offset] + page * f->page;
        [c scrollTo:target];
        c.atBottom = [c offset] >= [c maxOffset] - 4;
    }
    if (f->mode || f->scroll_bottom || f->scroll_key || f->page) [c scheduleFrost];
    // FS_WHATS_NATIVE_HISTORY_TEST=scroll: the reader scrolls up through the history, 1,200 points every 60 ms.
    const char *drive = getenv("FS_WHATS_NATIVE_HISTORY_TEST");
    // FS_WHATS_NATIVE_HISTORY_TEST=menu: a right click on a bubble, to see the menu's entries (cancelled by itself).
    if (drive && !strcmp(drive, "menu") && c.built && !c.driving) {
        c.driving = YES;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(3.0 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            NSRect vis = c.text.visibleRect;
            for (CGFloat y = NSMaxY(vis) - 40; y > NSMinY(vis); y -= 8) {
                NSPoint p = NSMakePoint(120, y);
                NSNumber *key = [c rowKeyAt:p];
                if (!key) { p.x = NSWidth(vis) - 120; key = [c rowKeyAt:p]; }
                if (key) { c.menuPoint = p; hlog([NSString stringWithFormat:@"right click at %@ on row %@", NSStringFromPoint(p), key]); [c rowKeyAction:9 key:key]; break; }
            }
        });
    }
    // FS_WHATS_NATIVE_HISTORY_TEST=resize: the window gets 140 points narrower, then wider again, to time the re-wrap.
    if (drive && !strcmp(drive, "resize") && c.built && !c.driving) {
        c.driving = YES;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(4.0 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            NSWindow *w = c.host.window;
            NSSize size = w.contentView.frame.size;
            hlog([NSString stringWithFormat:@"resize test from %.0f x %.0f", size.width, size.height]);
            [w setContentSize:NSMakeSize(size.width > 1000 ? size.width - 140 : size.width + 140, size.height)];
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(2.0 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
                [w setContentSize:size];
            });
        });
    }
    if (drive && !strcmp(drive, "scroll") && c.built && !c.driving) {
        c.driving = YES;
        __block int step = 0;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(2.0 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            dispatch_source_t timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
            dispatch_source_set_timer(timer, DISPATCH_TIME_NOW, 60 * NSEC_PER_MSEC, 0);
            dispatch_source_set_event_handler(timer, ^{
                NSClipView *clip = c.scroll.contentView;
                [clip scrollToPoint:NSMakePoint(0, MAX([c minOffset], [c offset] - 1200))];
                [c.scroll reflectScrolledClipView:clip];
                if (++step % 20 == 0) hlog([NSString stringWithFormat:@"scroll step %d: offset %.0f, %lu chars held, %ld rows", step, [c offset], (unsigned long)c.storage.length, (long)c.messages]);
                if (step >= 140) dispatch_source_cancel(timer);
            });
            dispatch_resume(timer);
            objc_setAssociatedObject(c, "timer", timer, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        });
    }
    applyChip(c, f, scale, host);
    applyBand(c, f, scale, host);
    applyHint(c, f, scale);
    applyToasts(c, f, scale, host);
    report(c, out);
    return true;
}

// Pops the message menu at the right click's place and returns the chosen item's index, or -1.
int32_t fs_history_menu(void *view, const FSHMenuItem *items, size_t count) {
    NSView *host = (__bridge NSView *)view;
    FSHController *c = objc_getAssociatedObject(host, &historyKey);
    if (!c || !count) return -1;
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@""];
    menu.autoenablesItems = NO;
    for (size_t i = 0; i < count; i++) {
        if (items[i].separator) { [menu addItem:NSMenuItem.separatorItem]; continue; }
        NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:str(items[i].label) action:@selector(menuChosen:) keyEquivalent:@""];
        item.target = c;
        item.tag = (NSInteger)i;
        item.enabled = items[i].enabled;
        [menu addItem:item];
    }
    c.chosen = -1;
    if (c.test) {
        hlog([NSString stringWithFormat:@"menu: %ld entries at %@", (long)menu.numberOfItems, NSStringFromPoint(c.menuPoint)]);
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.6 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{ [menu cancelTracking]; });
    }
    [menu popUpMenuPositioningItem:nil atLocation:c.menuPoint inView:c.text];
    return (int32_t)c.chosen;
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
