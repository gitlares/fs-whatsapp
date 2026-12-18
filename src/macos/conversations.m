// Offline AppKit browser. Rust owns the model. All callbacks are synchronous.
#import <AppKit/AppKit.h>
#import <ImageIO/ImageIO.h>

typedef struct { const uint8_t *data; size_t len; } FSText;
typedef bool (*FSFetch)(const void *, size_t, intptr_t, void *);
enum { FSPinned=1, FSUnread=2, FSFavorite=4, FSGroup=8, FSOutgoing=16, FSMuted=32 };

static NSString *string(FSText s) {
    return s.len ? [[NSString alloc] initWithBytes:s.data length:s.len encoding:NSUTF8StringEncoding] : @"";
}

@interface FSRow : NSObject
@property(copy) NSString *title, *preview, *time, *photo;
@property NSUInteger messages, unread, flags;
@end
@implementation FSRow
@end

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

static NSColor *green(void) {
    return [NSColor colorWithSRGBRed:0 green:0.52 blue:0.41 alpha:1];
}

static NSTextField *label(NSView *parent, CGFloat size, NSFontWeight weight, NSColor *color) {
    NSTextField *v = [NSTextField labelWithString:@""];
    v.font = [NSFont systemFontOfSize:size weight:weight];
    v.lineBreakMode = NSLineBreakByTruncatingTail;
    v.maximumNumberOfLines = 1;
    v.textColor = color;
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
    [[green() colorWithAlphaComponent:0.16] setFill];
    [[NSBezierPath bezierPathWithRoundedRect:NSInsetRect(self.bounds,7,2) xRadius:12 yRadius:12] fill];
}
@end

@interface FSChatCell : NSTableCellView
@property NSTextField *name, *time, *preview, *badge;
@property NSImageView *picture, *marker;
@end
@implementation FSChatCell
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        _name = label(self,14,NSFontWeightMedium,NSColor.labelColor);
        _time = label(self,11,NSFontWeightRegular,NSColor.secondaryLabelColor);
        _preview = label(self,12.5,NSFontWeightRegular,NSColor.secondaryLabelColor);
        _picture = avatar(self,44);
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
    _name.font = [NSFont systemFontOfSize:14 weight:unread ? NSFontWeightSemibold : NSFontWeightMedium];
    _time.textColor = unread ? green() : NSColor.secondaryLabelColor;
    _badge.hidden = !unread;
    _badge.stringValue = r.unread ? @(r.unread).stringValue : @"";
    _badge.layer.backgroundColor = (r.flags & FSMuted ? NSColor.systemGrayColor : green()).CGColor;
    NSString *symbol = r.flags & FSPinned ? @"pin.fill" : r.flags & FSMuted ? @"speaker.slash.fill" : nil;
    _marker.image = symbol ? [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:nil] : nil;
    self.needsLayout = YES;
}
- (void)layout {
    [super layout];
    CGFloat edge = self.bounds.size.width - 18;
    CGFloat t = ceil(_time.intrinsicContentSize.width)+8;
    _picture.frame = NSMakeRect(17,11,44,44);
    _time.frame = NSMakeRect(edge-t,36,t,16);
    _name.frame = NSMakeRect(73,34,MAX(0,edge-t-81),19);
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
    _preview.frame = NSMakeRect(73,13,MAX(0,edge-73),18);
}
@end

@interface FSMessageCell : NSTableCellView
@property NSTextField *body, *time;
@property BOOL outgoing;
@end
@implementation FSMessageCell
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        _body = label(self,14,NSFontWeightRegular,NSColor.labelColor);
        _time = label(self,11,NSFontWeightRegular,NSColor.secondaryLabelColor);
    }
    return self;
}
- (NSRect)bubble {
    CGFloat width = self.bounds.size.width;
    CGFloat size = MIN(width*0.8,ceil(_body.intrinsicContentSize.width + _time.intrinsicContentSize.width)+54);
    return NSMakeRect(_outgoing ? width-size-20 : 20,3,size,36);
}
- (void)layout {
    [super layout];
    NSRect b = [self bubble];
    CGFloat t = ceil(_time.intrinsicContentSize.width)+8;
    _body.frame = NSMakeRect(b.origin.x+12,11,MAX(0,b.size.width-36-t),20);
    _time.frame = NSMakeRect(NSMaxX(b)-t-11,10,t,16);
}
- (void)drawRect:(NSRect)dirty {
    BOOL dark = [[self.effectiveAppearance bestMatchFromAppearancesWithNames:
        @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
    NSColor *fill = _outgoing ? (dark ? [NSColor colorWithSRGBRed:0 green:0.35 blue:0.28 alpha:1] :
        [NSColor colorWithSRGBRed:0.85 green:0.99 blue:0.82 alpha:1]) :
        (dark ? NSColor.controlBackgroundColor : NSColor.whiteColor);
    [fill setFill];
    [[NSBezierPath bezierPathWithRoundedRect:[self bubble] xRadius:13 yRadius:13] fill];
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
@property NSSegmentedControl *filters;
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
    // Decode only a Retina-sized avatar, never the original at full resolution.
    if (r.photo.length) {
        NSURL *url = [NSURL fileURLWithPath:r.photo];
        CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)url,NULL);
        if (source) {
            NSDictionary *opts = @{(id)kCGImageSourceCreateThumbnailFromImageAlways:@YES,
                (id)kCGImageSourceCreateThumbnailWithTransform:@YES,
                (id)kCGImageSourceThumbnailMaxPixelSize:@88};
            CGImageRef cg = CGImageSourceCreateThumbnailAtIndex(source,0,(__bridge CFDictionaryRef)opts);
            CFRelease(source);
            if (cg) {
                image = [[NSImage alloc] initWithCGImage:cg size:NSMakeSize(44,44)];
                [_avatars setObject:image forKey:r.photo cost:CGImageGetBytesPerRow(cg)*CGImageGetHeight(cg)];
                CGImageRelease(cg);
                return image;
            }
        }
    }
    return [NSImage imageWithSystemSymbolName:r.flags & FSGroup ? @"person.2.circle.fill" :
        @"person.crop.circle.fill" accessibilityDescription:nil];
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
    FSRow *r = [self row:_current message:i];
    cell.body.stringValue = r.preview;
    cell.time.stringValue = r.time;
    cell.outgoing = (r.flags & FSOutgoing) != 0;
    cell.needsLayout = YES;
    cell.needsDisplay = YES;
    return cell;
}
- (void)tableViewSelectionDidChange:(NSNotification *)note {
    if (!_reloading && note.object == _chats && _chats.selectedRow >= 0)
        [self show:_indices[_chats.selectedRow].unsignedIntegerValue];
}
- (void)show:(NSUInteger)chat {
    _current = chat;
    FSRow *r = [self row:chat message:-1];
    _name.stringValue = r.title ?: @"FS Whats";
    _picture.hidden = !r;
    _picture.image = r ? [self photo:r] : nil;
    _messageCount = r.messages;
    [_messages reloadData];
    _empty.hidden = _messageCount != 0;
    _empty.stringValue = r ? r.preview : @"Select a conversation";
    if (_messageCount) [_messages scrollRowToVisible:_messageCount-1];
}
- (void)controlTextDidChange:(NSNotification *)note { [self filter:nil]; }
- (void)filter:(id)sender {
    NSString *query = [_search.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    NSUInteger mask[] = {0,FSUnread,FSFavorite,FSGroup};
    NSUInteger flag = mask[MAX(0,_filters.selectedSegment)];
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
    CGFloat h = size.height, w = 332, main = size.width - w - 1;
    left.view = [[NSView alloc] initWithFrame:NSMakeRect(0,0,w,h)];
    right.view = [[NSView alloc] initWithFrame:NSMakeRect(0,0,main,h)];
    NSSplitViewItem *sidebar = [NSSplitViewItem sidebarWithViewController:left];
    sidebar.minimumThickness = 295;
    sidebar.maximumThickness = 460;
    sidebar.canCollapse = YES;
    [_split addSplitViewItem:sidebar];
    NSSplitViewItem *detail = [NSSplitViewItem splitViewItemWithViewController:right];
    detail.minimumThickness = 360;
    [_split addSplitViewItem:detail];
    _split.view.frame = NSMakeRect(0,0,size.width,h);
    _window = [NSWindow windowWithContentViewController:_split];
    _window.styleMask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
        NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable;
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
    NSTextField *title = label(left.view,23,NSFontWeightBold,NSColor.labelColor);
    title.frame = NSMakeRect(16,h-43,w-32,31);
    title.stringValue = @"Chats";
    title.autoresizingMask = top;
    _search = [[NSSearchField alloc] initWithFrame:NSMakeRect(16,h-85,w-32,30)];
    _search.placeholderString = @"Search";
    _search.autoresizingMask = top;
    _search.delegate = self;
    [left.view addSubview:_search];
    _filters = [NSSegmentedControl segmentedControlWithLabels:@[@"All",@"Unread",@"Favorites",@"Groups"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(filter:)];
    _filters.selectedSegment = 0;
    _filters.segmentDistribution = NSSegmentDistributionFillProportionally;
    _filters.frame = NSMakeRect(14,h-123,w-28,28);
    _filters.autoresizingMask = top;
    [left.view addSubview:_filters];
    _chats = [self listIn:left.view top:135 height:66];
    _noResults = label(left.view,14,NSFontWeightMedium,NSColor.secondaryLabelColor);
    _noResults.stringValue = @"No conversations found";
    _noResults.alignment = NSTextAlignmentCenter;
    _noResults.frame = NSMakeRect(0,h/2-40,w,24);
    _noResults.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin | NSViewMaxYMargin;

    NSBox *back = [[NSBox alloc] initWithFrame:right.view.bounds];
    back.boxType = NSBoxCustom;
    back.borderWidth = 0;
    back.fillColor = [NSColor colorWithName:nil dynamicProvider:^NSColor *(NSAppearance *appearance) {
        return [[appearance bestMatchFromAppearancesWithNames:@[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]]
            isEqual:NSAppearanceNameDarkAqua] ? [NSColor colorWithWhite:0.11 alpha:1] :
            [NSColor colorWithSRGBRed:0.965 green:0.95 blue:0.925 alpha:1];
    }];
    back.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [right.view addSubview:back];
    _messages = [self listIn:right.view top:74 height:42];
    _messages.selectionHighlightStyle = NSTableViewSelectionHighlightStyleNone;
    _empty = label(right.view,15,NSFontWeightMedium,NSColor.secondaryLabelColor);
    _empty.alignment = NSTextAlignmentCenter;
    _empty.frame = NSMakeRect(22,h/2-15,main-44,30);
    _empty.autoresizingMask = _noResults.autoresizingMask;
    NSRect bar = NSMakeRect(14,h-62,main-28,50);
    NSView *header = [[NSView alloc] initWithFrame:NSMakeRect(0,0,bar.size.width,50)];
    if (@available(macOS 26.0,*)) {
        NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:bar];
        glass.cornerRadius = 25;
        glass.autoresizingMask = top;
        glass.contentView = header;
        [right.view addSubview:glass];
    } else {
        header.frame = bar;
        [right.view addSubview:header];
    }
    header.autoresizingMask = top;
    _picture = avatar(header,36);
    [_picture setFrameOrigin:NSMakePoint(8,7)];
    _name = label(header,15,NSFontWeightSemibold,NSColor.labelColor);
    _name.frame = NSMakeRect(55,15,main-200,20);
    _name.autoresizingMask = NSViewWidthSizable;
    NSTextField *mode = label(header,12,NSFontWeightRegular,NSColor.secondaryLabelColor);
    mode.stringValue = @"Read-only demo";
    mode.frame = NSMakeRect(main-148,16,104,18);
    mode.alignment = NSTextAlignmentRight;
    mode.autoresizingMask = NSViewMinXMargin;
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
    NSUInteger saved = _current;
    [_chats selectRowIndexes:[NSIndexSet indexSetWithIndex:1] byExtendingSelection:NO];
    if (_current != 1 || ![_name.stringValue isEqual:[self row:1 message:-1].title]) return NO;
    _search.stringValue = @"__no_such_fixture__";
    [self filter:nil];
    if (_chats.numberOfRows || _current != 1 || _noResults.hidden) return NO;
    _search.stringValue = _name.stringValue;
    [self filter:nil];
    if (_chats.selectedRow < 0 || _indices[_chats.selectedRow].unsignedIntegerValue != 1) return NO;
    _search.stringValue = @"";
    for (NSInteger i = 1; i <= 3; i++) {
        _filters.selectedSegment = i;
        [self filter:nil];
        for (NSNumber *n in _indices) {
            if (!([self row:n.unsignedIntegerValue message:-1].flags & (1u << i))) return NO;
        }
    }
    _filters.selectedSegment = 0;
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
                    double width, double height, FSText shot, uint64_t delay) {
    if (!NSThread.isMainThread) return false;
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        FSBrowser *browser = [FSBrowser new];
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
