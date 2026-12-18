// Offline AppKit browser. Rust owns the model. All callbacks are synchronous.
#import <AppKit/AppKit.h>
#import <ImageIO/ImageIO.h>

typedef struct { const uint8_t *data; size_t len; } FSText;
typedef bool (*FSFetch)(const void *, size_t, intptr_t, void *);
enum { FSPinned=1, FSUnread=2, FSFavorite=4, FSGroup=8, FSOutgoing=16, FSMuted=32, FSPrivate=64 };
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

@interface FSSelection : NSTableRowView
@end
@implementation FSSelection
- (NSBackgroundStyle)interiorBackgroundStyle { return NSBackgroundStyleNormal; }
- (void)drawSelectionInRect:(NSRect)r {
    [[NSColor.labelColor colorWithAlphaComponent:0.12] setFill];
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
        _badge.layer.cornerRadius = 9;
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
    _preview.textColor = unread && !(r.flags & FSMuted) ? green() : ink(YES);
    _badge.hidden = !unread;
    _badge.stringValue = r.unread ? @(r.unread).stringValue : @"";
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
        CGFloat w = MAX(18, ceil(_badge.intrinsicContentSize.width)+10);
        edge -= w;
        _badge.frame = NSMakeRect(edge,13,w,18);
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

// Measure with the same font, wrapping and insets used by the reusable cell.
static NSRect bubbleRect(FSRow *r, CGFloat width) {
    BOOL outgoing = r.flags & FSOutgoing;
    CGFloat limit = MIN(560, floor((width-36)*0.72));
    CGFloat stamp = ceil([r.time sizeWithAttributes:@{NSFontAttributeName:
        [NSFont systemFontOfSize:11]}].width)+ (outgoing ? 30 : 10);
    NSDictionary *font = @{NSFontAttributeName:[NSFont systemFontOfSize:13.5]};
    CGFloat line = ceil([r.preview sizeWithAttributes:font].width)+6;
    BOOL picture = r.thumbnail || r.photo.length;
    BOOL wrap = line+stamp+24 > limit || [r.preview containsString:@"\n"];
    CGFloat w = wrap ? limit : MIN(limit,MAX(picture ? 300 : 0,line+stamp+24));
    CGFloat h = 32;
    if (wrap) {
        NSRect bounds = [r.preview boundingRectWithSize:NSMakeSize(MAX(1,w-28),CGFLOAT_MAX)
            options:NSStringDrawingUsesLineFragmentOrigin | NSStringDrawingUsesFontLeading attributes:font];
        h = ceil(bounds.size.height)+30;
    }
    return NSMakeRect(outgoing ? width-w-18 : 18,3,w,h+(picture ? 178 : 0));
}

@interface FSMessageCell : NSTableCellView
@property NSTextField *body, *time;
@property NSImageView *photo;
@property FSRow *row;
@end
@implementation FSMessageCell
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        _body = label(self,13.5,NSFontWeightRegular,NSColor.labelColor);
        _body.maximumNumberOfLines = 0;
        _body.lineBreakMode = NSLineBreakByWordWrapping;
        _body.cell.wraps = YES;
        _time = label(self,11.5,NSFontWeightRegular,NSColor.secondaryLabelColor);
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
    NSRect b = bubbleRect(_row,self.bounds.size.width);
    CGFloat h = b.size.height-(_photo.hidden ? 0 : 178);
    CGFloat t = ceil(_time.intrinsicContentSize.width)+8;
    _photo.frame = NSMakeRect(b.origin.x+6,h+4,b.size.width-12,174);
    _body.frame = NSMakeRect(b.origin.x+10,h>32 ? 24 : 9,
        MAX(0,b.size.width-20-(h>32 ? 0 : t)),h>32 ? h-26 : 20);
    _time.frame = NSMakeRect(NSMaxX(b)-t-9,8,t,16);
}
- (void)drawRect:(NSRect)dirty {
    BOOL dark = [[self.effectiveAppearance bestMatchFromAppearancesWithNames:
        @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
    BOOL outgoing = _row.flags & FSOutgoing;
    NSColor *fill = outgoing ? (dark ? [NSColor colorWithSRGBRed:0 green:0.35 blue:0.28 alpha:1] :
        rgb(0xd9fdd3)) :
        (dark ? NSColor.controlBackgroundColor : NSColor.whiteColor);
    NSRect b = bubbleRect(_row,self.bounds.size.width);
    NSBezierPath *shape = [NSBezierPath bezierPathWithRoundedRect:b xRadius:12 yRadius:12];
    CGFloat x = outgoing ? NSMaxX(b) : NSMinX(b), dir = outgoing ? 1 : -1;
    [shape moveToPoint:NSMakePoint(x-dir*10,3)];
    [shape lineToPoint:NSMakePoint(x+dir*6,3)];
    [shape curveToPoint:NSMakePoint(x,14) controlPoint1:NSMakePoint(x,5) controlPoint2:NSMakePoint(x,10)];
    [shape closePath];
    [fill setFill];
    [shape fill];
}
@end

static NSView *glass(NSView *parent, NSRect frame, CGFloat radius, NSAutoresizingMaskOptions mask) {
    NSView *content = [[NSView alloc] initWithFrame:NSMakeRect(0,0,frame.size.width,frame.size.height)];
    NSView *panel;
    if (@available(macOS 26.0,*)) {
        NSGlassEffectView *effect = [[NSGlassEffectView alloc] initWithFrame:frame];
        effect.cornerRadius = radius;
        effect.tintColor = [NSColor.controlBackgroundColor colorWithAlphaComponent:166.0/255];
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
    // conversation::chat_glass_shadow, shared by name, actions and composer.
    NSShadow *lift = [NSShadow new];
    lift.shadowOffset = NSMakeSize(0,-2);
    lift.shadowBlurRadius = 10;
    lift.shadowColor = [NSColor.blackColor colorWithAlphaComponent:50*0.55/255];
    panel.wantsLayer = YES;
    panel.shadow = lift;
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
    button.contentTintColor = ink(YES);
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
@property NSView *detail, *namePlate, *footer;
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
    return bubbleRect([self message:i],table.bounds.size.width).size.height+6;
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
    _send.contentTintColor = typed ? green() : NSColor.secondaryLabelColor;
    _send.toolTip = typed ? @"Send locally" : @"Microphone";
    CGFloat height = MIN(96,MAX(20,ceil([_input.cell cellSizeForBounds:
        NSMakeRect(0,0,_input.bounds.size.width,CGFLOAT_MAX)].height)));
    NSRect frame = _footer.frame;
    frame.size.height = height+22;
    _footer.frame = frame;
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
    FSRow *r = [FSRow new];
    r.flags = FSOutgoing;
    r.preview = _input.stringValue;
    r.time = [NSDateFormatter localizedStringFromDate:NSDate.date
        dateStyle:NSDateFormatterNoStyle timeStyle:NSDateFormatterShortStyle];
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
    CGFloat start = _split.splitViewItems.firstObject.collapsed && !(_window.styleMask & NSWindowStyleMaskFullScreen) ? 98 : 15;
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
    if (r.flags & FSOutgoing) {
        NSMutableAttributedString *stamp = [cell.time.attributedStringValue mutableCopy];
        [stamp appendAttributedString:[[NSAttributedString alloc] initWithString:@" ✓✓"
            attributes:@{NSForegroundColorAttributeName:rgb(0x027eb5),NSFontAttributeName:cell.time.font,
                         NSKernAttributeName:@(-2)}]];
        cell.time.attributedStringValue = stamp;
    }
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
- (void)filter:(id)sender {
    NSString *query = [_search.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    NSUInteger flag = filterFlags[_selectedFilter];
    for (NSButton *b in _filters) {
        BOOL active = b.tag == _selectedFilter;
        b.layer.backgroundColor = [green() colorWithAlphaComponent:active ? 0.19 : 0].CGColor;
        b.layer.borderWidth = active ? 0 : 1;
        b.contentTintColor = active ? green() : NSColor.secondaryLabelColor;
    }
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
- (void)find:(id)sender {
    _split.splitViewItems.firstObject.collapsed = NO;
    [_window makeFirstResponder:_search];
    [_search selectText:nil];
}
- (void)windowWillClose:(NSNotification *)note {
    [NSApp stop:nil];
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
    NSSplitViewItem *sidebar = [NSSplitViewItem sidebarWithViewController:left];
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
    NSTextField *title = label(left.view,20,NSFontWeightBold,NSColor.labelColor);
    title.frame = NSMakeRect(90,h-44,w-184,28);
    title.stringValue = @"Chats";
    title.autoresizingMask = top;
    icon(left.view,NSMakeRect(w-84,h-46,32,32),@"sidebar.left",@"Toggle sidebar",
        _split,@selector(toggleSidebar:)).autoresizingMask = rightTop;
    icon(left.view,NSMakeRect(w-46,h-46,32,32),@"square.and.pencil",@"New chat",
        self,@selector(find:)).autoresizingMask = rightTop;
    NSView *rail = [[NSView alloc] initWithFrame:NSMakeRect(0,0,52,h-60)];
    rail.autoresizingMask = NSViewHeightSizable;
    rail.wantsLayer = YES;
    rail.layer.backgroundColor = [NSColor.labelColor colorWithAlphaComponent:0.055].CGColor;
    [left.view addSubview:rail];
    NSArray *symbols = @[@"message",@"phone",@"circle.dashed",@"person.2",@"star",@"archivebox",@"gearshape"];
    NSArray *tips = @[@"Chats",@"Calls",@"Updates",@"Communities",@"Favorites",@"Archive",@"Settings"];
    for (NSInteger i=0; i<7; i++) {
        NSButton *b = icon(rail,NSMakeRect(8,i<4 ? h-104-i*44 : 48+(6-i)*44,36,36),
            symbols[i],tips[i],self,i==0 || i==4 ? @selector(choose:) : @selector(offline:));
        b.tag = i==4 ? 3 : 0;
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
    _search = [[NSSearchField alloc] initWithFrame:NSMakeRect(66,h-98,w-80,34)];
    _search.placeholderString = @"Search";
    _search.font = [NSFont systemFontOfSize:14];
    _search.controlSize = NSControlSizeLarge;
    _search.autoresizingMask = top;
    _search.delegate = self;
    [left.view addSubview:_search];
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
        b.font = [NSFont systemFontOfSize:12 weight:NSFontWeightMedium];
        CGFloat len = ceil([name sizeWithAttributes:@{NSFontAttributeName:b.font}].width)+16;
        b.frame = NSMakeRect(pos,0,len,28);
        b.wantsLayer = YES;
        b.layer.cornerRadius = 14;
        b.layer.borderColor = NSColor.separatorColor.CGColor;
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
    _empty = label(_detail,15,NSFontWeightMedium,NSColor.secondaryLabelColor);
    _empty.alignment = NSTextAlignmentCenter;
    _empty.frame = NSMakeRect(22,h/2-15,main-44,30);
    _empty.autoresizingMask = _noResults.autoresizingMask;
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
    _send.wantsLayer = YES;
    _send.layer.cornerRadius = 18;
    _send.layer.backgroundColor = [NSColor.windowBackgroundColor colorWithAlphaComponent:0.8].CGColor;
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
    toggle.target = _split;
    NSMenu *window = main.itemArray[3].submenu;
    [window addItemWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"];
    [window addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
    NSApp.mainMenu = main;
}

// Exercise the actual table delegates with fixture data, not a second UI model.
- (BOOL)check {
    if (_count < 2 || _indices.count != _count) return NO;
    if (NSIsEmptyRect(_filters.firstObject.visibleRect)) return NO;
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
