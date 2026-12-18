// Offline AppKit browser. Rust owns the model. All callbacks are synchronous.
#import <AppKit/AppKit.h>
#import <ImageIO/ImageIO.h>

typedef struct { const uint8_t *data; size_t len; } FSText;
typedef bool (*FSFetch)(const void *, size_t, intptr_t, void *);
enum { FSPinned=1, FSUnread=2, FSFavorite=4, FSGroup=8, FSOutgoing=16, FSMuted=32, FSPrivate=64,
       FSStartsRun=128 };
static const NSUInteger filterFlags[] = {0,FSUnread,FSPrivate,FSFavorite,FSGroup};

static NSString *string(FSText s) {
    return s.len ? [[NSString alloc] initWithBytes:s.data length:s.len encoding:NSUTF8StringEncoding] : @"";
}

@interface FSRow : NSObject
@property(copy) NSString *title, *preview, *time, *photo;
@property NSData *thumbnail;
@property NSUInteger messages, unread, flags;
@end
@implementation FSRow
@end

void fs_browser_thumbnail(void *ref, const uint8_t *bytes, size_t len) {
    FSRow *r = (__bridge FSRow *)ref;
    r.thumbnail = [NSData dataWithBytes:bytes length:len];
}

void fs_browser_fill(void *ref, FSText title, FSText preview, FSText time, FSText photo,
                     size_t messages, uint32_t unread, uint32_t flags) {
    FSRow *r = (__bridge FSRow *)ref;
    r.title = string(title);
    r.preview = string(preview);
    r.time = string(time);
    r.photo = string(photo);
    r.messages = messages;
    r.unread = unread;
    r.flags = flags;
}

// Light palette from theme::Palette::light. Retain AppKit's adaptive dark labels.
static NSColor *rgb(unsigned hex) {
    return [NSColor colorWithSRGBRed:(hex>>16)/255.0 green:((hex>>8)&255)/255.0 blue:(hex&255)/255.0 alpha:1];
}
static NSColor *ink(BOOL secondary) {
    return [NSColor colorWithName:nil dynamicProvider:^NSColor *(NSAppearance *appearance) {
        if ([[appearance bestMatchFromAppearancesWithNames:@[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]]
            isEqual:NSAppearanceNameDarkAqua]) return secondary ? NSColor.secondaryLabelColor : NSColor.labelColor;
        return rgb(secondary ? 0x515f67 : 0x111b21);
    }];
}
static NSColor *green(void) {
    return rgb(0x008069);
}

static NSTextField *label(NSView *parent, CGFloat size, NSFontWeight weight, NSColor *color) {
    NSTextField *v = [NSTextField labelWithString:@""];
    v.font = [NSFont systemFontOfSize:size weight:weight];
    v.lineBreakMode = NSLineBreakByTruncatingTail;
    v.maximumNumberOfLines = 1;
    v.textColor = color == NSColor.labelColor ? ink(NO) : color == NSColor.secondaryLabelColor ? ink(YES) : color;
    [parent addSubview:v];
    return v;
}

static NSImageView *avatar(NSView *parent, CGFloat side) {
    NSImageView *v = [[NSImageView alloc] initWithFrame:NSMakeRect(0,0,side,side)];
    v.imageScaling = NSImageScaleProportionallyUpOrDown;
    v.wantsLayer = YES;
    v.layer.cornerRadius = side/2;
    v.layer.masksToBounds = YES;
    v.contentTintColor = green();
    [parent addSubview:v];
    return v;
}

// Match widgets::search_field without replacing the native field editor,
// keyboard navigation, search accessibility role or clear action.
@interface FSFlatSearchCell : NSSearchFieldCell
@end
@implementation FSFlatSearchCell
- (NSRect)searchTextRectForBounds:(NSRect)bounds {
    return NSMakeRect(NSMinX(bounds)+32,NSMidY(bounds)-10,MAX(0,NSWidth(bounds)-62),20);
}
- (NSRect)searchButtonRectForBounds:(NSRect)bounds {
    return NSMakeRect(NSMinX(bounds)+9,NSMidY(bounds)-9,18,18);
}
- (NSRect)cancelButtonRectForBounds:(NSRect)bounds {
    return NSMakeRect(NSMaxX(bounds)-26,NSMidY(bounds)-9,18,18);
}
@end

@interface FSFlatSearch : NSSearchField
@end
@implementation FSFlatSearch
+ (Class)cellClass { return FSFlatSearchCell.class; }
- (void)drawRect:(NSRect)dirty {
    [[ink(NO) colorWithAlphaComponent:self.currentEditor ? 0.14 : 0.08] setFill];
    [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:17 yRadius:17] fill];
    [super drawRect:dirty];
}
- (void)textDidBeginEditing:(NSNotification *)notification {
    [super textDidBeginEditing:notification];
    self.needsDisplay = YES;
}
- (void)textDidEndEditing:(NSNotification *)notification {
    [super textDidEndEditing:notification];
    self.needsDisplay = YES;
}
@end

// Let the original theme's translucent rail and panel tints follow AppKit
// appearance changes. A cached layer background would freeze the light colour.
@interface FSSidebarTint : NSView
@property BOOL rail;
@end
@implementation FSSidebarTint
- (void)drawRect:(NSRect)dirty {
    BOOL dark = [[self.effectiveAppearance bestMatchFromAppearancesWithNames:
        @[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
    NSColor *base = self.rail ? NSColor.blackColor : (dark ? rgb(0x111b21) : NSColor.whiteColor);
    [[base colorWithAlphaComponent:self.rail ? (dark ? 0.22 : 0.05) : 0.35] setFill];
    NSRectFillUsingOperation(dirty,NSCompositingOperationSourceOver);
}
@end

@interface FSSelection : NSTableRowView
@end
@implementation FSSelection
- (NSBackgroundStyle)interiorBackgroundStyle { return NSBackgroundStyleNormal; }
- (void)drawSelectionInRect:(NSRect)r {
    [[ink(NO) colorWithAlphaComponent:0.12] setFill];
    [[NSBezierPath bezierPathWithRoundedRect:NSInsetRect(self.bounds,8,2) xRadius:10 yRadius:10] fill];
}
@end

@interface FSChatCell : NSTableCellView
@property NSTextField *name, *time, *preview, *badge;
@property NSImageView *picture, *marker;
@end
@implementation FSChatCell
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        _name = label(self,13.5,NSFontWeightRegular,NSColor.labelColor);
        _time = label(self,11.5,NSFontWeightRegular,NSColor.secondaryLabelColor);
        _preview = label(self,12.5,NSFontWeightRegular,NSColor.secondaryLabelColor);
        _picture = avatar(self,48);
        _badge = label(self,11,NSFontWeightSemibold,NSColor.whiteColor);
        _badge.alignment = NSTextAlignmentCenter;
        _badge.wantsLayer = YES;
        _badge.layer.cornerRadius = 10;
        _badge.layer.masksToBounds = YES;
        _marker = [[NSImageView alloc] init];
        _marker.contentTintColor = NSColor.secondaryLabelColor;
        [self addSubview:_marker];
    }
    return self;
}
- (void)update:(FSRow *)r photo:(NSImage *)photo {
    _picture.image = photo;
    _name.stringValue = r.title;
    _preview.stringValue = r.preview;
    _time.stringValue = r.time;
    BOOL unread = (r.flags & FSUnread) != 0;
    _name.font = [NSFont systemFontOfSize:13.5 weight:unread ? NSFontWeightSemibold : NSFontWeightRegular];
    _time.textColor = unread ? green() : ink(YES);
    _preview.textColor = ink(YES);
    _badge.hidden = !unread;
    _badge.stringValue = r.unread > 99 ? @"99+" : r.unread ? @(r.unread).stringValue : @"";
    _badge.layer.backgroundColor = (r.flags & FSMuted ? NSColor.systemGrayColor : green()).CGColor;
    NSString *symbol = r.flags & FSPinned ? @"pin.fill" : r.flags & FSMuted ? @"speaker.slash.fill" : nil;
    _marker.image = symbol ? [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:nil] : nil;
    self.needsLayout = YES;
}
- (void)layout {
    [super layout];
    CGFloat edge = self.bounds.size.width - 14;
    CGFloat t = ceil(_time.intrinsicContentSize.width)+8;
    _picture.frame = NSMakeRect(14,10,48,48);
    _time.frame = NSMakeRect(edge-t,37,t,16);
    _name.frame = NSMakeRect(76,35,MAX(0,edge-t-84),19);
    if (!_badge.hidden) {
        CGFloat w = MAX(20, ceil(_badge.intrinsicContentSize.width)+12);
        edge -= w;
        _badge.frame = NSMakeRect(edge,11,w,20);
        edge -= 5;
    }
    if (_marker.image) {
        edge -= 14;
        _marker.frame = NSMakeRect(edge,15,14,14);
        edge -= 5;
    }
    _preview.frame = NSMakeRect(76,12,MAX(0,edge-76),18);
}
@end

// Match conversation::text_margin, footer_width and widgets::bubble_shape.
// AppKit draws in an unflipped cell, so the tail is at NSMaxY.
typedef struct {
    NSRect bubble, body, stamp, picture;
    CGFloat height;
} FSBubbleLayout;

static FSBubbleLayout layoutBubble(FSRow *r, CGFloat width) {
    BOOL outgoing = r.flags & FSOutgoing;
    CGFloat limit = MAX(64,MIN(560,floor((width-36)*0.72)));
    CGFloat clock = ceil([r.time sizeWithAttributes:@{NSFontAttributeName:
        [NSFont systemFontOfSize:11]}].width);
    CGFloat ticks = outgoing ? 19 : 0;
    CGFloat footer = clock+ticks;
    NSDictionary *font = @{NSFontAttributeName:[NSFont systemFontOfSize:13.5]};
    CGFloat line = ceil([r.preview sizeWithAttributes:font].width);
    BOOL picture = r.thumbnail || r.photo.length;
    CGFloat media = picture ? 178 : 0;
    CGFloat textHeight = 17, last = line;
    CGFloat inner = MIN(limit,MAX(picture ? 280 : 0,line+footer+8));
    if (line > limit || [r.preview containsString:@"\n"]) {
        // Only wrapped text needs the last line's actual width. Leave room
        // for the time on that line whenever it fits.
        NSTextStorage *storage = [[NSTextStorage alloc] initWithString:r.preview attributes:font];
        NSLayoutManager *manager = [NSLayoutManager new];
        NSTextContainer *container = [[NSTextContainer alloc] initWithSize:NSMakeSize(limit,CGFLOAT_MAX)];
        container.lineFragmentPadding = 0;
        [manager addTextContainer:container];
        [storage addLayoutManager:manager];
        [manager ensureLayoutForTextContainer:container];
        NSRect used = [manager usedRectForTextContainer:container];
        textHeight = MAX(17,ceil(used.size.height));
        last = manager.numberOfGlyphs ? ceil([manager lineFragmentUsedRectForGlyphAtIndex:
            manager.numberOfGlyphs-1 effectiveRange:NULL].size.width) : 0;
        inner = MIN(limit,MAX(picture ? 280 : 0,MAX(ceil(used.size.width),last+footer+8)));
    }
    CGFloat extra = last+footer+8 > inner ? 15 : 0;
    CGFloat h = MAX(32,textHeight+10+extra)+media;
    CGFloat w = inner+20;
    CGFloat x = outgoing ? width-w-18 : 18;
    FSBubbleLayout result;
    result.bubble = NSMakeRect(x,2,w,h);
    result.body = NSMakeRect(x+8,2+floor((h-media-textHeight+extra)/2),inner+4,textHeight+1);
    result.stamp = NSMakeRect(x+w-10-footer-2,7,clock+4,15);
    result.picture = NSMakeRect(x+6,h-media+1,w-12,media-6);
    result.height = h+3+((r.flags & FSStartsRun) ? 5 : 0);
    return result;
}

static NSBezierPath *bubblePath(NSRect b, NSUInteger flags) {
    BOOL first = flags & FSStartsRun, right = flags & FSOutgoing;
    CGFloat left = NSMinX(b), edge = NSMaxX(b), top = NSMaxY(b), bottom = NSMinY(b);
    NSBezierPath *path = [NSBezierPath bezierPath];
    [path moveToPoint:NSMakePoint(NSMidX(b),top)];
    if (first && right) {
        [path lineToPoint:NSMakePoint(edge+8,top)];
        [path lineToPoint:NSMakePoint(edge,top-11)];
    } else {
        [path appendBezierPathWithArcFromPoint:NSMakePoint(edge,top) toPoint:NSMakePoint(edge,bottom) radius:10];
    }
    [path appendBezierPathWithArcFromPoint:NSMakePoint(edge,bottom) toPoint:NSMakePoint(left,bottom) radius:10];
    [path appendBezierPathWithArcFromPoint:NSMakePoint(left,bottom) toPoint:NSMakePoint(left,top) radius:10];
    if (first && !right) {
        [path lineToPoint:NSMakePoint(left,top-11)];
        [path lineToPoint:NSMakePoint(left-8,top)];
    } else {
        [path appendBezierPathWithArcFromPoint:NSMakePoint(left,top) toPoint:NSMakePoint(edge,top) radius:10];
    }
    [path closePath];
    return path;
}

@interface FSMessageCell : NSTableCellView
@property NSTextField *body, *time;
@property NSImageView *photo;
@property FSRow *row;
@property FSBubbleLayout metrics;
@end
@implementation FSMessageCell
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        _body = label(self,13.5,NSFontWeightRegular,NSColor.labelColor);
        _body.maximumNumberOfLines = 0;
        _body.lineBreakMode = NSLineBreakByWordWrapping;
        _body.cell.wraps = YES;
        _time = label(self,11,NSFontWeightRegular,NSColor.secondaryLabelColor);
        _time.alignment = NSTextAlignmentRight;
        _photo = [NSImageView new];
        _photo.imageScaling = NSImageScaleProportionallyUpOrDown;
        _photo.wantsLayer = YES;
        _photo.layer.masksToBounds = YES;
        _photo.layer.cornerRadius = 9;
        [self addSubview:_photo];
    }
    return self;
}
- (void)layout {
    [super layout];
    _metrics = layoutBubble(_row,self.bounds.size.width);
    _photo.frame = _photo.hidden ? NSZeroRect : _metrics.picture;
    _body.frame = _metrics.body;
    _time.frame = _metrics.stamp;
    self.needsDisplay = YES;
}
- (void)drawRect:(NSRect)dirty {
    BOOL dark = [[self.effectiveAppearance bestMatchFromAppearancesWithNames:
        @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
    BOOL outgoing = _row.flags & FSOutgoing;
    NSColor *fill = outgoing ? (dark ? rgb(0x005c4b) : rgb(0xd9fdd3)) :
        (dark ? rgb(0x202c33) : NSColor.whiteColor);
    NSRect b = _metrics.bubble;
    NSBezierPath *shape = bubblePath(b,_row.flags);
    [NSGraphicsContext saveGraphicsState];
    NSShadow *shadow = [NSShadow new];
    shadow.shadowOffset = NSMakeSize(0,-2);
    shadow.shadowBlurRadius = 6;
    shadow.shadowColor = [NSColor.blackColor colorWithAlphaComponent:52.0/255];
    [shadow set];
    [[fill blendedColorWithFraction:dark ? 0.128 : 0.48 ofColor:NSColor.whiteColor] setFill];
    [bubblePath(NSOffsetRect(b,0,1),_row.flags) fill];
    [NSGraphicsContext restoreGraphicsState];
    [fill setFill];
    [shape fill];
    if (outgoing) {
        CGFloat x = NSMaxX(b)-25, y = NSMidY(_metrics.stamp);
        NSBezierPath *ticks = [NSBezierPath bezierPath];
        ticks.lineWidth = 1.25;
        ticks.lineCapStyle = NSLineCapStyleRound;
        ticks.lineJoinStyle = NSLineJoinStyleRound;
        [ticks moveToPoint:NSMakePoint(x+1,y)];
        [ticks lineToPoint:NSMakePoint(x+4,y-3)];
        [ticks lineToPoint:NSMakePoint(x+10,y+4)];
        [ticks moveToPoint:NSMakePoint(x+7,y-1.5)];
        [ticks lineToPoint:NSMakePoint(x+8.5,y-3)];
        [ticks lineToPoint:NSMakePoint(x+14.5,y+4)];
        [rgb(0x027eb5) setStroke];
        [ticks stroke];
    }
}
@end

// AppKit owns the material, contrast and shadow. The 166/255 white layer
// in the Metal renderer was for a raw blur. Tinting system glass with it
// again makes the controls look opaque.
static NSView *glass(NSView *parent, NSRect frame, CGFloat radius, NSAutoresizingMaskOptions mask) {
    NSView *content = [[NSView alloc] initWithFrame:NSMakeRect(0,0,frame.size.width,frame.size.height)];
    NSView *panel;
    if (@available(macOS 26.0,*)) {
        NSGlassEffectView *effect = [[NSGlassEffectView alloc] initWithFrame:frame];
        effect.cornerRadius = radius;
        effect.contentView = content;
        panel = effect;
    } else {
        NSVisualEffectView *effect = [[NSVisualEffectView alloc] initWithFrame:frame];
        effect.material = NSVisualEffectMaterialPopover;
        effect.blendingMode = NSVisualEffectBlendingModeWithinWindow;
        effect.wantsLayer = YES;
        effect.layer.cornerRadius = radius;
        effect.layer.masksToBounds = YES;
        [effect addSubview:content];
        panel = effect;
    }
    content.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    panel.autoresizingMask = mask;
    [parent addSubview:panel];
    return content;
}

static NSImage *symbol(NSString *name, NSString *title) {
    NSImage *img = [NSImage imageWithSystemSymbolName:name accessibilityDescription:title];
    return [img imageWithSymbolConfiguration:[NSImageSymbolConfiguration
        configurationWithPointSize:16 weight:NSFontWeightMedium]];
}
static NSButton *icon(NSView *view, NSRect frame, NSString *name, NSString *title, id target, SEL action) {
    NSButton *button = [NSButton buttonWithImage:symbol(name,title) target:target action:action];
    button.bordered = NO;
    button.frame = frame;
    button.toolTip = title;
    button.contentTintColor = NSColor.labelColor;
    [view addSubview:button];
    return button;
}

@interface FSWallpaper : NSView
@property NSImage *tile;
@end
@implementation FSWallpaper
- (void)drawRect:(NSRect)dirty {
    BOOL dark = [[self.effectiveAppearance bestMatchFromAppearancesWithNames:
        @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
    [(dark ? [NSColor colorWithWhite:0.11 alpha:1] :
        rgb(0xf5f2ec)) setFill];
    NSRectFill(dirty);
    CGContextRef ctx = NSGraphicsContext.currentContext.CGContext;
    CGContextSaveGState(ctx);
    CGContextSetBlendMode(ctx, dark ? kCGBlendModeScreen : kCGBlendModeDifference);
    CGContextSetAlpha(ctx,dark ? 20.0/227 : 30.0/230);
    CGImageRef image = [_tile CGImageForProposedRect:NULL context:nil hints:nil];
    for (CGFloat x=0; x<NSMaxX(dirty); x+=470)
        for (CGFloat y=0; y<NSMaxY(dirty); y+=470)
            if (image) CGContextDrawImage(ctx,CGRectMake(x,y,470,470),image);
    CGContextRestoreGState(ctx);
}
@end

// Frost only the two narrow strips beneath the floating controls. AppKit
// samples the scrolling transcript in-window. The mask is independent of
// the window width and never needs a screenshot or a scroll callback.
@interface FSScrollFrost : NSVisualEffectView
@end
@implementation FSScrollFrost
- (NSView *)hitTest:(NSPoint)point { return nil; }
- (instancetype)initWithFrame:(NSRect)frame top:(BOOL)top {
    if ((self = [super initWithFrame:frame])) {
        self.material = NSVisualEffectMaterialHeaderView;
        self.blendingMode = NSVisualEffectBlendingModeWithinWindow;
        self.autoresizingMask = NSViewWidthSizable | (top ? NSViewMinYMargin : 0);
        // Same 60pt header, 24pt extension and eased edge as header_veil.
        self.maskImage = [NSImage imageWithSize:NSMakeSize(1,84) flipped:NO
            drawingHandler:^BOOL(NSRect rect) {
                for (NSInteger y=0; y<84; y++) {
                    CGFloat distance = top ? 83-y : y;
                    CGFloat t = MIN(1,MAX(0,(distance-39)/45.0));
                    [[NSColor.blackColor colorWithAlphaComponent:1-t*t*(3-2*t)] setFill];
                    NSRectFill(NSMakeRect(0,y,1,1));
                }
                return YES;
            }];
    }
    return self;
}
@end

@interface FSBrowser : NSObject <NSTableViewDataSource,NSTableViewDelegate,NSSearchFieldDelegate,NSWindowDelegate>
@property const void *model;
@property FSFetch fetch;
@property NSUInteger count, current, messageCount;
@property NSWindow *window;
@property NSSplitViewController *split;
@property NSTableView *chats, *messages;
@property NSSearchField *search;
@property NSMutableArray<NSButton *> *filters;
@property NSInteger selectedFilter;
@property NSInteger drawnFilter;
@property NSView *detail, *namePlate, *footer;
@property NSView *restorePlate;
@property NSButton *restoreButton;
@property FSScrollFrost *bottomFrost;
@property NSMutableArray<NSView *> *actions;
@property NSButton *send;
@property NSTextField *input;
@property NSPopover *popover;
@property NSImage *tile;
@property NSUInteger baseCount;
@property NSMutableDictionary<NSNumber *, NSString *> *drafts;
@property NSMutableDictionary<NSNumber *, NSMutableArray<FSRow *> *> *sent;
@property NSTextField *name, *empty, *noResults;
@property NSImageView *picture;
@property NSCache<NSString *, NSImage *> *avatars;
@property NSMutableArray<NSNumber *> *indices;
@property BOOL reloading, success;
@end

@implementation FSBrowser
- (FSRow *)row:(NSUInteger)chat message:(NSInteger)message {
    if (!_model || chat >= _count) return nil;
    FSRow *r = [FSRow new];
    return _fetch(_model,chat,message,(__bridge void *)r) ? r : nil;
}

- (NSImage *)photo:(FSRow *)r {
    NSImage *image = [_avatars objectForKey:r.photo];
    if (image) return image;
    // Bound decoding for both avatars and inline photo previews.
    if (r.photo.length || r.thumbnail) {
        CGImageSourceRef source = r.thumbnail ?
            CGImageSourceCreateWithData((__bridge CFDataRef)r.thumbnail,NULL) :
            CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:r.photo],NULL);
        if (source) {
            NSDictionary *opts = @{(id)kCGImageSourceCreateThumbnailFromImageAlways:@YES,
                (id)kCGImageSourceCreateThumbnailWithTransform:@YES,
                (id)kCGImageSourceThumbnailMaxPixelSize:r.title.length ? @96 : @600};
            CGImageRef cg = CGImageSourceCreateThumbnailAtIndex(source,0,(__bridge CFDictionaryRef)opts);
            CFRelease(source);
            if (cg) {
                image = [[NSImage alloc] initWithCGImage:cg size:NSZeroSize];
                if (r.photo.length) [_avatars setObject:image forKey:r.photo cost:CGImageGetBytesPerRow(cg)*CGImageGetHeight(cg)];
                CGImageRelease(cg);
                return image;
            }
        }
    }
    return [NSImage imageWithSystemSymbolName:r.flags & FSGroup ? @"person.2.circle.fill" :
        @"person.crop.circle.fill" accessibilityDescription:nil];
}

- (FSRow *)message:(NSUInteger)i {
    if (i < _baseCount) return [self row:_current message:i];
    return _sent[@(_current)][i-_baseCount];
}
- (CGFloat)tableView:(NSTableView *)table heightOfRow:(NSInteger)i {
    if (table == _chats) return 68;
    return layoutBubble([self message:i],table.bounds.size.width).height;
}
- (void)tableViewColumnDidResize:(NSNotification *)note {
    if (note.object != _messages || !_messageCount) return;
    [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
        context.duration = 0;
        [self.messages noteHeightOfRowsWithIndexesChanged:
            [NSIndexSet indexSetWithIndexesInRange:NSMakeRange(0,self.messageCount)]];
    } completionHandler:nil];
}
- (void)updateInput {
    BOOL typed = [_input.stringValue stringByTrimmingCharactersInSet:
        NSCharacterSet.whitespaceAndNewlineCharacterSet].length > 0;
    _send.image = symbol(typed ? @"arrow.up.circle.fill" : @"mic",typed ? @"Send locally" : @"Microphone");
    _send.contentTintColor = typed ? green() : NSColor.labelColor;
    _send.toolTip = typed ? @"Send locally" : @"Microphone";
    CGFloat height = MIN(96,MAX(20,ceil([_input.cell cellSizeForBounds:
        NSMakeRect(0,0,_input.bounds.size.width,CGFLOAT_MAX)].height)));
    NSRect frame = _footer.frame;
    frame.size.height = height+22;
    _footer.frame = frame;
    _bottomFrost.frame = NSMakeRect(0,0,_detail.bounds.size.width,NSMaxY(frame)+24);
    _input.frame = NSMakeRect(72,11,frame.size.width-122,height);
    NSScrollView *scroll = _messages.enclosingScrollView;
    scroll.contentInsets = NSEdgeInsetsMake(66,0,frame.size.height+18,0);
}
- (void)sendLocal:(NSButton *)sender {
    if (_current >= _count) return;
    if (![_input.stringValue stringByTrimmingCharactersInSet:
          NSCharacterSet.whitespaceAndNewlineCharacterSet].length) {
        if (sender) [self offline:sender];
        return;
    }
    FSRow *r = [self row:_current message:-2];
    if (!r) return;
    if (_sent[@(_current)].count) r.flags &= ~FSStartsRun;
    r.preview = _input.stringValue;
    if (!_sent[@(_current)]) _sent[@(_current)] = [NSMutableArray array];
    [_sent[@(_current)] addObject:r];
    _input.stringValue = @"";
    [self updateInput];
    _messageCount++;
    _empty.hidden = YES;
    [_messages reloadData];
    [_messages scrollRowToVisible:_messageCount-1];
    [_window makeFirstResponder:_input];
}
- (BOOL)control:(NSControl *)control textView:(NSTextView *)editor doCommandBySelector:(SEL)cmd {
    if (control != _input || cmd != @selector(insertNewline:)) return NO;
    if (NSApp.currentEvent.modifierFlags & (NSEventModifierFlagShift|NSEventModifierFlagOption))
        [editor insertNewlineIgnoringFieldEditor:nil];
    else [self sendLocal:nil];
    return YES;
}
- (void)emoji:(id)sender {
    [_window makeFirstResponder:_input];
    [NSApp orderFrontCharacterPalette:sender];
}
- (void)offline:(NSButton *)button {
    NSMenu *menu = [NSMenu new];
    [menu addItemWithTitle:[button.toolTip stringByAppendingString:@" · Unavailable in offline demo"]
        action:nil keyEquivalent:@""];
    [menu popUpMenuPositioningItem:nil atLocation:NSMakePoint(0,button.bounds.size.height) inView:button];
}
- (void)findMessage:(NSButton *)sender {
    NSSearchField *field = [[NSSearchField alloc] initWithFrame:NSMakeRect(12,12,240,30)];
    field.placeholderString = @"Search in conversation";
    field.target = self;
    field.action = @selector(matchMessage:);
    NSViewController *controller = [NSViewController new];
    controller.view = [[NSView alloc] initWithFrame:NSMakeRect(0,0,264,54)];
    [controller.view addSubview:field];
    _popover = [NSPopover new];
    _popover.behavior = NSPopoverBehaviorTransient;
    _popover.contentViewController = controller;
    [_popover showRelativeToRect:sender.bounds ofView:sender preferredEdge:NSRectEdgeMinY];
    [field.window makeFirstResponder:field];
}
- (void)matchMessage:(NSSearchField *)field {
    for (NSInteger i = (NSInteger)_messageCount-1; i >= 0; --i) {
        if ([[self message:i].preview localizedStandardContainsString:field.stringValue]) {
            [_messages scrollRowToVisible:i];
            break;
        }
    }
}
- (void)positionControls {
    CGFloat width = _detail.bounds.size.width;
    BOOL collapsed = _split.splitViewItems.firstObject.collapsed;
    CGFloat start = 15;
    _restorePlate.hidden = !collapsed;
    if (collapsed) {
        CGFloat x = (_window.styleMask & NSWindowStyleMaskFullScreen) ? 15 : 90;
        _restorePlate.frame = NSMakeRect(x,_detail.bounds.size.height-48,36,36);
        start = x+48;
    }
    _picture.frame = NSMakeRect(start,_detail.bounds.size.height-50,40,40);
    CGFloat x = width-16;
    for (NSView *panel in _actions.reverseObjectEnumerator) {
        panel.hidden = x-start < 236;
        if (panel.hidden) [panel setFrameOrigin:NSMakePoint(-100,-100)];
        if (!panel.hidden) {
            [panel setFrameOrigin:NSMakePoint(x-36,_detail.bounds.size.height-48)];
            x -= 48;
        }
    }
    CGFloat nameWidth = MAX(48,MIN(348,MIN(x-start-48,ceil(_name.intrinsicContentSize.width)+28)));
    _namePlate.frame = NSMakeRect(start+48,_detail.bounds.size.height-46,nameWidth,32);
    _name.frame = NSMakeRect(12,6,nameWidth-24,20);
}
- (void)resized:(NSNotification *)note {
    [self positionControls];
    [self updateInput];
}
- (void)choose:(NSButton *)sender {
    _selectedFilter = sender.tag;
    NSButton *chip = _filters[_selectedFilter];
    [chip scrollRectToVisible:chip.bounds];
    [self filter:nil];
}
- (NSInteger)numberOfRowsInTableView:(NSTableView *)table {
    return table == _chats ? _indices.count : _messageCount;
}
- (BOOL)tableView:(NSTableView *)table shouldSelectRow:(NSInteger)row { return table == _chats; }
- (NSTableRowView *)tableView:(NSTableView *)table rowViewForRow:(NSInteger)row {
    if (table != _chats) return nil;
    FSSelection *view = [table makeViewWithIdentifier:@"selection" owner:nil];
    if (!view) {
        view = [FSSelection new];
        view.identifier = @"selection";
    }
    return view;
}
- (NSView *)tableView:(NSTableView *)table viewForTableColumn:(NSTableColumn *)column row:(NSInteger)i {
    if (table == _chats) {
        FSChatCell *cell = [table makeViewWithIdentifier:@"chat" owner:nil];
        if (!cell) {
            cell = [[FSChatCell alloc] initWithFrame:NSZeroRect];
            cell.identifier = @"chat";
        }
        FSRow *r = [self row:_indices[i].unsignedIntegerValue message:-1];
        [cell update:r photo:[self photo:r]];
        return cell;
    }
    FSMessageCell *cell = [table makeViewWithIdentifier:@"message" owner:nil];
    if (!cell) {
        cell = [[FSMessageCell alloc] initWithFrame:NSZeroRect];
        cell.identifier = @"message";
    }
    FSRow *r = [self message:i];
    cell.row = r;
    cell.time.textColor = ink(YES);
    cell.photo.image = r.thumbnail || r.photo.length ? [self photo:r] : nil;
    cell.photo.hidden = !cell.photo.image;
    cell.body.stringValue = r.preview;
    cell.time.stringValue = r.time;
    cell.needsLayout = YES;
    cell.needsDisplay = YES;
    return cell;
}
- (void)tableViewSelectionDidChange:(NSNotification *)note {
    if (!_reloading && note.object == _chats && _chats.selectedRow >= 0)
        [self show:_indices[_chats.selectedRow].unsignedIntegerValue];
}
- (void)show:(NSUInteger)chat {
    if (_current < _count) _drafts[@(_current)] = _input.stringValue;
    _current = chat;
    _input.stringValue = _drafts[@(chat)] ?: @"";
    _footer.hidden = chat >= _count;
    [self updateInput];
    FSRow *r = [self row:chat message:-1];
    _name.stringValue = r.title ?: @"FS Whats";
    _picture.hidden = !r;
    _picture.image = r ? [self photo:r] : nil;
    _baseCount = r.messages;
    _messageCount = _baseCount + _sent[@(chat)].count;
    [self positionControls];
    [_messages reloadData];
    _empty.hidden = _messageCount != 0;
    _empty.stringValue = r ? r.preview : @"Select a conversation";
    if (_messageCount) [_messages scrollRowToVisible:_messageCount-1];
}
- (void)controlTextDidChange:(NSNotification *)note {
    if (note.object == _input) [self updateInput];
    else [self filter:nil];
}
- (void)updateChips {
    if (_drawnFilter == _selectedFilter) return;
    _drawnFilter = _selectedFilter;
    for (NSButton *b in _filters) {
        BOOL active = b.tag == _selectedFilter;
        b.state = active ? NSControlStateValueOn : NSControlStateValueOff;
        b.layer.backgroundColor = [green() colorWithAlphaComponent:active ? 0.18 : 0].CGColor;
        b.layer.borderWidth = active ? 0 : 1;
        NSMutableAttributedString *title = [b.attributedTitle mutableCopy];
        [title addAttribute:NSForegroundColorAttributeName value:active ? green() : ink(YES)
                      range:NSMakeRange(0,title.length)];
        b.attributedTitle = title;
    }
}
- (void)filter:(id)sender {
    NSString *query = [_search.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    NSUInteger flag = filterFlags[_selectedFilter];
    [self updateChips];
    _reloading = YES;
    [_indices removeAllObjects];
    NSInteger selection = -1;
    for (NSUInteger i = 0; i < _count; i++) {
        @autoreleasepool {
            if (flag || query.length) {
                FSRow *r = [self row:i message:-1];
                if (flag && !(r.flags & flag)) continue;
                if (query.length && ![r.title localizedStandardContainsString:query] &&
                    ![r.preview localizedStandardContainsString:query]) continue;
            }
            if (i == _current) selection = _indices.count;
            [_indices addObject:@(i)];
        }
    }
    [_chats reloadData];
    [_chats selectRowIndexes:selection < 0 ? [NSIndexSet indexSet] :
        [NSIndexSet indexSetWithIndex:selection] byExtendingSelection:NO];
    _noResults.hidden = _indices.count != 0;
    _reloading = NO;
}
- (void)toggleSidebar:(id)sender {
    NSSplitViewItem *item = _split.splitViewItems.firstObject;
    BOOL collapse = !item.collapsed;
    [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
        context.duration = NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion ? 0 : 0.2;
        [item.animator setCollapsed:collapse];
    } completionHandler:^{
        [self positionControls];
    }];
    [self positionControls];
}
- (void)find:(id)sender {
    _split.splitViewItems.firstObject.collapsed = NO;
    [self positionControls];
    [_window makeFirstResponder:_search];
    [_search selectText:nil];
}
- (void)windowWillClose:(NSNotification *)note {
    [NSApp stop:nil];
    // A timer-driven demo capture may have no pending keyboard or mouse event.
    [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined
        location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil
        subtype:0 data1:0 data2:0] atStart:YES];
}

- (NSTableView *)listIn:(NSView *)parent top:(CGFloat)top height:(CGFloat)height {
    NSRect rect = parent.bounds;
    rect.size.height -= top;
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:rect];
    scroll.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    scroll.drawsBackground = NO;
    scroll.hasVerticalScroller = YES;
    scroll.autohidesScrollers = YES;
    NSTableView *table = [[NSTableView alloc] initWithFrame:scroll.contentView.bounds];
    table.style = NSTableViewStylePlain;
    table.headerView = nil;
    table.intercellSpacing = NSZeroSize;
    table.rowHeight = height;
    table.backgroundColor = NSColor.clearColor;
    table.columnAutoresizingStyle = NSTableViewUniformColumnAutoresizingStyle;
    table.focusRingType = NSFocusRingTypeNone;
    NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:@"content"];
    column.width = scroll.contentSize.width;
    column.resizingMask = NSTableColumnAutoresizingMask;
    [table addTableColumn:column];
    scroll.documentView = table;
    [parent addSubview:scroll];
    return table;
}

- (void)open:(NSSize)size {
    _avatars = [NSCache new];
    _avatars.totalCostLimit = 1024*1024;
    _indices = [NSMutableArray array];
    _split = [NSSplitViewController new];
    NSViewController *left = [NSViewController new], *right = [NSViewController new];
    CGFloat h = size.height, w = 352, main = size.width - w - 1;
    left.view = [[NSView alloc] initWithFrame:NSMakeRect(0,0,w,h)];
    right.view = [[NSView alloc] initWithFrame:NSMakeRect(0,0,main,h)];
    NSSplitViewItem *sidebar = [NSSplitViewItem splitViewItemWithViewController:left];
    sidebar.minimumThickness = 332;
    sidebar.maximumThickness = 460;
    sidebar.canCollapse = YES;
    [_split addSplitViewItem:sidebar];
    NSSplitViewItem *detail = [NSSplitViewItem splitViewItemWithViewController:right];
    detail.minimumThickness = 360;
    [_split addSplitViewItem:detail];
    _split.view.frame = NSMakeRect(0,0,size.width,h);
    _window = [NSWindow windowWithContentViewController:_split];
    _window.styleMask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
        NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable | NSWindowStyleMaskFullSizeContentView;
    _window.opaque = NO;
    _window.backgroundColor = NSColor.clearColor;
    _window.titlebarAppearsTransparent = YES;
    _window.titleVisibility = NSWindowTitleHidden;
    _window.titlebarSeparatorStyle = NSTitlebarSeparatorStyleNone;
    _window.movableByWindowBackground = YES;
    _window.releasedWhenClosed = NO;
    _window.delegate = self;
    _window.title = @"FS Whats · AppKit";
    _window.contentMinSize = NSMakeSize(700,440);
    [_window setContentSize:size];
    [_window center];
    [_split.splitView setPosition:w ofDividerAtIndex:0];
    h = left.view.bounds.size.height;
    w = left.view.bounds.size.width;
    main = right.view.bounds.size.width;
    NSAutoresizingMaskOptions top = NSViewMinYMargin | NSViewWidthSizable;
    NSAutoresizingMaskOptions rightTop = NSViewMinXMargin | NSViewMinYMargin;
    // One material behind the list and navigation rail, as in macos::vibrancy.
    // A standard sidebar split item would composite a second material over it.
    NSView *backdrop;
    if (@available(macOS 26.0,*)) {
        NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:left.view.bounds];
        glass.cornerRadius = 0;
        backdrop = glass;
    } else {
        NSVisualEffectView *blur = [[NSVisualEffectView alloc] initWithFrame:left.view.bounds];
        blur.material = NSVisualEffectMaterialSidebar;
        blur.blendingMode = NSVisualEffectBlendingModeBehindWindow;
        blur.state = NSVisualEffectStateFollowsWindowActiveState;
        backdrop = blur;
    }
    backdrop.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [left.view addSubview:backdrop];
    FSSidebarTint *tint = [[FSSidebarTint alloc] initWithFrame:left.view.bounds];
    tint.autoresizingMask = backdrop.autoresizingMask;
    [left.view addSubview:tint];
    NSTextField *title = label(left.view,20,NSFontWeightBold,NSColor.labelColor);
    title.frame = NSMakeRect(90,h-44,w-184,28);
    title.stringValue = @"Chats";
    title.autoresizingMask = top;
    icon(left.view,NSMakeRect(w-84,h-46,32,32),@"sidebar.left",@"Toggle sidebar",
        self,@selector(toggleSidebar:)).autoresizingMask = rightTop;
    icon(left.view,NSMakeRect(w-46,h-46,32,32),@"square.and.pencil",@"New chat",
        self,@selector(find:)).autoresizingMask = rightTop;
    FSSidebarTint *rail = [[FSSidebarTint alloc] initWithFrame:NSMakeRect(0,0,52,h-60)];
    rail.autoresizingMask = NSViewHeightSizable;
    rail.rail = YES;
    [left.view addSubview:rail];
    NSArray *symbols = @[@"message",@"phone",@"circle.dashed",@"person.2",@"star",@"archivebox",@"gearshape"];
    NSArray *tips = @[@"Chats",@"Calls",@"Updates",@"Communities",@"Favorites",@"Archive",@"Settings"];
    for (NSInteger i=0; i<7; i++) {
        NSButton *b = icon(rail,NSMakeRect(8,i<4 ? h-104-i*44 : 48+(6-i)*44,36,36),
            symbols[i],tips[i],self,i==0 || i==4 ? @selector(choose:) : @selector(offline:));
        b.tag = i==4 ? 3 : 0;
        b.contentTintColor = ink(i!=0);
        b.image = [b.image imageWithSymbolConfiguration:[NSImageSymbolConfiguration
            configurationWithPointSize:17 weight:NSFontWeightRegular]];
        if (i<4) b.autoresizingMask = NSViewMinYMargin;
        if (!i) {
            b.wantsLayer = YES;
            b.layer.cornerRadius = 10;
            b.layer.backgroundColor = [NSColor.labelColor colorWithAlphaComponent:0.10].CGColor;
        }
    }
    NSImageView *account = avatar(rail,32);
    account.frame = NSMakeRect(10,9,32,32);
    account.image = symbol(@"person.crop.circle.fill",@"Demo account");
    _search = [[FSFlatSearch alloc] initWithFrame:NSMakeRect(66,h-98,w-80,34)];
    _search.controlSize = NSControlSizeLarge;
    _search.bordered = NO;
    _search.bezeled = NO;
    _search.drawsBackground = NO;
    _search.focusRingType = NSFocusRingTypeNone;
    _search.font = [NSFont systemFontOfSize:14];
    _search.textColor = ink(NO);
    _search.placeholderAttributedString = [[NSAttributedString alloc] initWithString:@"Search"
        attributes:@{NSForegroundColorAttributeName:ink(YES),NSFontAttributeName:_search.font}];
    _search.autoresizingMask = top;
    _search.delegate = self;
    [left.view addSubview:_search];
    _drawnFilter = -1;
    _filters = [NSMutableArray array];
    NSScrollView *strip = [[NSScrollView alloc] initWithFrame:NSMakeRect(66,h-140,w-80,28)];
    strip.drawsBackground = NO;
    strip.autoresizingMask = top;
    [left.view addSubview:strip];
    NSView *chips = [[NSView alloc] initWithFrame:strip.contentView.bounds];
    NSUInteger unread = 0, direct = 0;
    for (NSUInteger i=0; i<_count; ++i) {
        NSUInteger flags = [self row:i message:-1].flags;
        if (flags & FSUnread) unread++;
        if (flags & FSPrivate) direct++;
    }
    CGFloat pos = 0;
    for (NSString *name in @[@"All", [NSString stringWithFormat:@"Unread %@",@(unread)],
                              [NSString stringWithFormat:@"Private %@",@(direct)],@"Favorites",@"Groups"]) {
        NSButton *b = [NSButton buttonWithTitle:name target:self action:@selector(choose:)];
        b.tag = _filters.count;
        b.bordered = NO;
        NSMutableAttributedString *text = [[NSMutableAttributedString alloc] initWithString:name
            attributes:@{NSFontAttributeName:[NSFont systemFontOfSize:12.5 weight:NSFontWeightMedium]}];
        NSRange space = [name rangeOfString:@" "];
        if (space.location != NSNotFound) {
            [text addAttribute:NSKernAttributeName value:@1.5 range:space];
            [text addAttribute:NSFontAttributeName value:[NSFont systemFontOfSize:11.5]
                         range:NSMakeRange(NSMaxRange(space),name.length-NSMaxRange(space))];
        }
        b.attributedTitle = text;
        CGFloat len = ceil(text.size.width)+18;
        b.frame = NSMakeRect(pos,0,len,28);
        b.wantsLayer = YES;
        b.layer.cornerRadius = 14;
        b.layer.borderColor = [ink(NO) colorWithAlphaComponent:0.18].CGColor;
        [chips addSubview:b];
        [_filters addObject:b];
        pos += len+4;
    }
    chips.frame = NSMakeRect(0,0,pos,28);
    strip.documentView = chips;
    _chats = [self listIn:left.view top:156 height:68];
    _chats.enclosingScrollView.frame = NSMakeRect(52,0,w-52,h-156);
    _noResults = label(left.view,14,NSFontWeightMedium,NSColor.secondaryLabelColor);
    _noResults.stringValue = @"No conversations found";
    _noResults.alignment = NSTextAlignmentCenter;
    _noResults.frame = NSMakeRect(52,h/2-40,w-52,24);
    _noResults.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin | NSViewMaxYMargin;
    _detail = right.view;
    FSWallpaper *back = [[FSWallpaper alloc] initWithFrame:right.view.bounds];
    back.tile = _tile;
    back.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [_detail addSubview:back];
    _messages = [self listIn:_detail top:0 height:38];
    _messages.enclosingScrollView.automaticallyAdjustsContentInsets = NO;
    _messages.selectionHighlightStyle = NSTableViewSelectionHighlightStyleNone;
    [_detail addSubview:[[FSScrollFrost alloc] initWithFrame:NSMakeRect(0,h-84,main,84) top:YES]];
    _bottomFrost = [[FSScrollFrost alloc] initWithFrame:NSMakeRect(0,0,main,74) top:NO];
    [_detail addSubview:_bottomFrost];
    _empty = label(_detail,15,NSFontWeightMedium,NSColor.secondaryLabelColor);
    _empty.alignment = NSTextAlignmentCenter;
    _empty.frame = NSMakeRect(22,h/2-15,main-44,30);
    _empty.autoresizingMask = _noResults.autoresizingMask;
    NSView *restore = glass(_detail,NSMakeRect(90,h-48,36,36),18,NSViewMinYMargin);
    _restorePlate = _detail.subviews.lastObject;
    _restoreButton = icon(restore,restore.bounds,@"sidebar.left",@"Show sidebar",self,@selector(toggleSidebar:));
    _picture = avatar(_detail,40);
    NSView *plate = glass(_detail,NSMakeRect(63,h-46,180,32),12,NSViewMinYMargin);
    _namePlate = _detail.subviews.lastObject;
    _name = label(plate,15,NSFontWeightSemibold,NSColor.labelColor);
    _actions = [NSMutableArray array];
    NSArray *tools = @[@"note.text",@"photo",@"magnifyingglass",@"video",@"phone",@"ellipsis"];
    NSArray *names = @[@"Notes",@"Media",@"Search",@"Video call",@"Call",@"More"];
    for (NSUInteger i=0; i<tools.count; i++) {
        NSView *circle = glass(_detail,NSMakeRect(0,h-48,36,36),18,rightTop);
        icon(circle,circle.bounds,tools[i],names[i],self,i==2 ? @selector(findMessage:) : @selector(offline:));
        [_actions addObject:_detail.subviews.lastObject];
    }
    NSView *bar = glass(_detail,NSMakeRect(9,8,main-18,42),24,NSViewWidthSizable);
    _footer = _detail.subviews.lastObject;
    icon(bar,NSMakeRect(3,3,36,36),@"plus",@"Attach",self,@selector(offline:));
    icon(bar,NSMakeRect(35,3,36,36),@"face.smiling",@"Emoji",self,@selector(emoji:));
    _input = [[NSTextField alloc] initWithFrame:NSMakeRect(72,11,main-140,20)];
    _input.placeholderString = @"Type a message";
    _input.bordered = NO;
    _input.drawsBackground = NO;
    _input.focusRingType = NSFocusRingTypeNone;
    _input.font = [NSFont systemFontOfSize:14.5];
    _input.cell.wraps = YES;
    _input.autoresizingMask = NSViewWidthSizable;
    _input.delegate = self;
    [bar addSubview:_input];
    _send = icon(bar,NSMakeRect(main-57,3,36,36),@"mic",@"Microphone",self,@selector(sendLocal:));
    _send.autoresizingMask = NSViewMinXMargin;
    _drafts = [NSMutableDictionary dictionary];
    _sent = [NSMutableDictionary dictionary];
    [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(resized:)
        name:NSViewFrameDidChangeNotification object:_detail];
    _detail.postsFrameChangedNotifications = YES;
    _chats.delegate = _messages.delegate = self;
    _chats.dataSource = _messages.dataSource = self;
    [self filter:nil];
    [self show:_current];
    [_window makeKeyAndOrderFront:nil];
    [_window makeFirstResponder:_chats];
}

- (void)menus {
    NSMenu *main = [NSMenu new];
    for (NSString *title in @[@"FS Whats",@"Edit",@"View",@"Window"]) {
        NSMenuItem *item = [main addItemWithTitle:title action:nil keyEquivalent:@""];
        item.submenu = [[NSMenu alloc] initWithTitle:title];
    }
    NSMenu *app = main.itemArray[0].submenu;
    [app addItemWithTitle:@"Quit FS Whats" action:@selector(performClose:) keyEquivalent:@"q"].target = _window;
    NSMenu *edit = main.itemArray[1].submenu;
    [edit addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [edit addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [edit addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [edit addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    [edit addItemWithTitle:@"Find Chats" action:@selector(find:) keyEquivalent:@"f"].target = self;
    NSMenu *view = main.itemArray[2].submenu;
    NSMenuItem *toggle = [view addItemWithTitle:@"Toggle Sidebar" action:@selector(toggleSidebar:) keyEquivalent:@"s"];
    toggle.keyEquivalentModifierMask = NSEventModifierFlagControl | NSEventModifierFlagCommand;
    toggle.target = self;
    NSMenu *window = main.itemArray[3].submenu;
    [window addItemWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"];
    [window addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
    NSApp.mainMenu = main;
}

// Exercise the actual table delegates with fixture data, not a second UI model.
- (BOOL)check {
    if (_count < 2 || _indices.count != _count) return NO;
    if (NSIsEmptyRect(_filters.firstObject.visibleRect)) return NO;
    if (_window.opaque || _search.isBezeled || _search.isBordered || _search.drawsBackground ||
        ![_search.cell isKindOfClass:FSFlatSearchCell.class]) return NO;
    [self find:nil];
    if (!_search.currentEditor) return NO;
    [_window makeFirstResponder:_chats];
    if (@available(macOS 26.0,*)) {
        for (NSView *panel in [_actions arrayByAddingObjectsFromArray:@[_namePlate,_footer]]) {
            if (![panel isKindOfClass:NSGlassEffectView.class]) return NO;
            NSGlassEffectView *effect = (NSGlassEffectView *)panel;
            if (effect.style != NSGlassEffectViewStyleRegular || effect.tintColor || effect.contentView.isOpaque) return NO;
        }
    }
    NSAppearance *inherited = _window.appearance;
    for (NSAppearanceName name in @[NSAppearanceNameDarkAqua,NSAppearanceNameAqua]) {
        _window.appearance = [NSAppearance appearanceNamed:name];
        [_window.contentView layoutSubtreeIfNeeded];
        for (NSView *v in @[_footer,_namePlate,_actions.firstObject]) {
            if (![[v.effectiveAppearance bestMatchFromAppearancesWithNames:
                @[NSAppearanceNameDarkAqua,NSAppearanceNameAqua]] isEqual:name]) return NO;
        }
    }
    _window.appearance = inherited;
    NSUInteger saved = _current;
    [_chats selectRowIndexes:[NSIndexSet indexSetWithIndex:1] byExtendingSelection:NO];
    if (_current != 1 || ![_name.stringValue isEqual:[self row:1 message:-1].title]) return NO;
    _input.stringValue = @"Fixture draft";
    [self show:0];
    if (_input.stringValue.length) return NO;
    [self show:1];
    if (![_input.stringValue isEqual:@"Fixture draft"]) return NO;
    [self sendLocal:nil];
    if (_messageCount != _baseCount+1 || _input.stringValue.length ||
        ![[self message:_baseCount].preview isEqual:@"Fixture draft"]) return NO;
    _input.stringValue = @"Second bubble";
    [self sendLocal:nil];
    FSRow *second = [self message:_baseCount+1];
    if (!(second.flags & FSOutgoing) || (second.flags & FSStartsRun)) return NO;
    FSBubbleLayout layout = layoutBubble(second,_messages.bounds.size.width);
    if (layout.height-layout.bubble.size.height != 3) return NO;
    [_sent removeAllObjects];
    [self show:1];
    _search.stringValue = @"__no_such_fixture__";
    [self filter:nil];
    if (_chats.numberOfRows || _current != 1 || _noResults.hidden) return NO;
    _search.stringValue = _name.stringValue;
    [self filter:nil];
    if (_chats.selectedRow < 0 || _indices[_chats.selectedRow].unsignedIntegerValue != 1) return NO;
    _search.stringValue = @"";
    for (NSInteger i = 1; i <= 4; i++) {
        _selectedFilter = i;
        [self filter:nil];
        for (NSNumber *n in _indices) {
            if (!([self row:n.unsignedIntegerValue message:-1].flags & filterFlags[i])) return NO;
        }
    }
    _selectedFilter = 0;
    [self show:saved];
    [self filter:nil];
    return _chats.numberOfRows == (NSInteger)_count;
}

- (BOOL)capture:(NSString *)path {
    NSView *content = _window.contentView;
    [content layoutSubtreeIfNeeded];
    NSBitmapImageRep *image = [content bitmapImageRepForCachingDisplayInRect:content.bounds];
    if (!image) return NO;
    [content cacheDisplayInRect:content.bounds toBitmapImageRep:image];
    NSData *data = [image representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    return [data writeToFile:path atomically:YES];
}
@end

bool fs_browser_run(const void *model, FSFetch fetch, size_t count, size_t selected,
                    double width, double height, FSText shot, uint64_t delay, const uint8_t *tile, size_t len) {
    if (!NSThread.isMainThread) return false;
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        FSBrowser *browser = [FSBrowser new];
        browser.tile = [[NSImage alloc] initWithData:[NSData dataWithBytes:tile length:len]];
        browser.model = model;
        browser.fetch = fetch;
        browser.count = count;
        browser.current = selected;
        [browser open:NSMakeSize(MAX(700,width),MAX(440,height))];
        [browser menus];
        [NSApp activateIgnoringOtherApps:YES];
        browser.success = !shot.len;
        NSTimer *timer = nil;
        if (shot.len) {
            NSString *path = string(shot);
            timer = [NSTimer scheduledTimerWithTimeInterval:MAX(0.1,delay/1000.0) repeats:NO block:^(NSTimer * __unused t) {
                BOOL check = [NSProcessInfo.processInfo.environment[@"FS_WHATS_APPKIT_CHECK"] isEqual:@"1"];
                browser.success = (!check || [browser check]) && [browser capture:path];
                [browser.window close];
            }];
        }
        [NSApp run];
        [timer invalidate];
        browser.model = NULL;
        browser.chats.dataSource = browser.messages.dataSource = nil;
        browser.chats.delegate = browser.messages.delegate = nil;
        browser.window.delegate = nil;
        return browser.success;
    }
}
