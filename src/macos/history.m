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
#import <objc/runtime.h>
#include <stdint.h>
#include <string.h>

typedef struct { const uint8_t *ptr; size_t len; } FSHStr;
typedef struct { FSHStr text; int64_t ts; uint8_t from_me; } FSHItem;
typedef struct { double x, y, w, h, radius; } FSHHole;
typedef struct {
    uint8_t shown;
    double glass[4], avatar[4], radius;
    FSHStr title, subtitle, picture, initials;
    uint8_t fill[4], text[4], sub[4], on_avatar[4];
} FSHChip;
typedef struct {
    double x, y, w, h, ppp, inset_top, inset_bottom;
    uint8_t hidden, reset;
    FSHChip chip;
    const FSHHole *holes; size_t hole_count;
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

@interface FSHText : NSTextView
@property(weak) FSHController *owner;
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
@property double lastDrift, lastHeight;
@property(copy) NSString *holeSignature;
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

- (void)scrolled:(NSNotification *)n {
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
    self.lastHeight = NSHeight(self.text.frame);
    if (self.atBottom && !self.programmatic) [self scrollTo:[self maxOffset]];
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

// Cuts the rectangles egui draws itself (title, hint) out of the history, so that what is
// painted there shows, and the history still runs under the glass beside them.
static void applyHoles(FSHController *c, const FSHFrame *f, CGFloat scale, NSPoint topLeft) {
    NSMutableString *sig = [NSMutableString stringWithFormat:@"%.1f,%.1f;", NSWidth(c.scroll.bounds), NSHeight(c.scroll.bounds)];
    for (size_t i = 0; i < f->hole_count; i++)
        [sig appendFormat:@"%.1f,%.1f,%.1f,%.1f,%.1f;", f->holes[i].x, f->holes[i].y, f->holes[i].w, f->holes[i].h, f->holes[i].radius];
    if ([sig isEqualToString:c.holeSignature]) return;
    c.holeSignature = sig;
    c.scroll.wantsLayer = YES;
    if (!f->hole_count) { c.scroll.layer.mask = nil; return; }
    NSRect bounds = c.scroll.bounds;
    CGMutablePathRef path = CGPathCreateMutable();
    CGPathAddRect(path, NULL, bounds);
    for (size_t i = 0; i < f->hole_count; i++) {
        const FSHHole *h = &f->holes[i];
        CGFloat lx = h->x * scale - topLeft.x, ly = h->y * scale - topLeft.y;
        CGRect r = CGRectMake(lx, NSHeight(bounds) - ly - h->h * scale, h->w * scale, h->h * scale);
        CGFloat radius = MIN(h->radius * scale, MIN(r.size.width, r.size.height) / 2);
        CGPathAddRoundedRect(path, NULL, r, radius, radius);
    }
    CAShapeLayer *mask = [CAShapeLayer layer];
    mask.frame = bounds;
    mask.path = path;
    mask.fillRule = kCAFillRuleEvenOdd;
    CGPathRelease(path);
    c.scroll.layer.mask = mask;
}

@interface FSHPass : NSView
@end
@implementation FSHPass
- (NSView *)hitTest:(NSPoint)point { return nil; }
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
        NSView *body = [[NSView alloc] initWithFrame:NSZeroRect];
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
    c.chipLayer.hidden = !k->shown || f->hidden;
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
    CGFloat padX = 14 * scale, w = NSWidth(g) - 2 * padX;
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
    if (c.test && !c.chipLogged) {
        c.chipLogged = YES;
        hlog([NSString stringWithFormat:@"title chip: glass %@ avatar %@ name '%@' (%.0f x %.0f)", NSStringFromRect(g), NSStringFromRect(a), c.chipName.stringValue.length ? @"set" : @"empty", NSWidth(c.chipName.frame), NSHeight(c.chipName.frame)]);
    }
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
    applyChip(c, f, scale, host);
    applyHoles(c, f, scale, NSMakePoint(f->x * scale, (f->y) * scale));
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
