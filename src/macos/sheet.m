// The window's dialogs as system sheets. Rust describes one dialog as JSON
// (title, paragraphs, fields, check boxes, a searchable list, buttons) and
// applies every answer. This file owns the
// NSAlert, its text fields and its table. NSAlert is the system's own sheet,
// so macOS 26 gives it Liquid Glass and decides the transparency. The alert's
// buttons are re-pointed at this controller so the sheet stays up until Rust
// closes the dialog (a form can wait on a result), and Escape and Command+.
// are taken by a key monitor so a translated Cancel still answers them.

#import <Cocoa/Cocoa.h>
#import <ImageIO/ImageIO.h>
#include <dlfcn.h>

typedef void (*FSSNotify)(const uint8_t *json, size_t len);

static CGFloat const kAccessoryWidth = 330;
static CGFloat const kPickerWidth = 380;
static CGFloat const kRowHeight = 48;

// A sheet keeps only a display-sized thumbnail and, for an animated pack,
// one hovered WebP source. Original files never cross the event callback.
static NSImage *FSSImage(CGImageSourceRef source, size_t frame, NSInteger pixels) {
    if (!source) return nil;
    NSDictionary *options = @{
        (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
        (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @(pixels),
        (__bridge NSString *)kCGImageSourceShouldCache: @NO
    };
    CGImageRef thumb = CGImageSourceCreateThumbnailAtIndex(source, frame, (__bridge CFDictionaryRef)options);
    if (!thumb) return nil;
    NSImage *image = [[NSImage alloc] initWithCGImage:thumb size:NSZeroSize];
    CGImageRelease(thumb);
    return image;
}

static NSImage *FSSStill(NSString *path, NSInteger pixels) {
    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path], NULL);
    NSImage *image = FSSImage(source, 0, pixels);
    if (source) CFRelease(source);
    return image;
}

static NSRect FSSFit(NSSize original, NSRect box) {
    CGFloat scale = MIN(NSWidth(box) / MAX(1, original.width), NSHeight(box) / MAX(1, original.height));
    CGFloat w = original.width * scale, h = original.height * scale;
    return NSMakeRect(NSMidX(box) - w / 2, NSMidY(box) - h / 2, w, h);
}

// Position and side length stay in source pixels regardless of Retina scale.
@interface FSSCrop : NSView
@property (nonatomic, strong) NSImage *image;
@property (nonatomic) NSSize original;
@property (nonatomic) NSRect crop;
@property (nonatomic) NSPoint start;
@property (nonatomic) NSPoint anchor;
@property (nonatomic, copy) void (^changed)(void);
@end

@implementation FSSCrop
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (void)resetCursorRects { [self addCursorRect:self.bounds cursor:NSCursor.openHandCursor]; }
- (void)drawRect:(NSRect)dirty {
    NSRect box = FSSFit(self.original, self.bounds);
    [self.image drawInRect:box fromRect:NSZeroRect operation:NSCompositingOperationSourceOver
                  fraction:1 respectFlipped:YES hints:nil];
    CGFloat scale = NSWidth(box) / self.original.width;
    NSRect crop = NSMakeRect(box.origin.x + scale * self.crop.origin.x, box.origin.y + scale * self.crop.origin.y,
                             NSWidth(self.crop) * scale, NSHeight(self.crop) * scale);
    NSBezierPath *shade = [NSBezierPath bezierPathWithRect:box];
    [shade appendBezierPathWithRect:crop];
    shade.windingRule = NSWindingRuleEvenOdd;
    [[NSColor.blackColor colorWithAlphaComponent:0.48] setFill];
    [shade fill];
    [NSColor.whiteColor setStroke];
    [NSBezierPath strokeRect:NSInsetRect(crop, 0.5, 0.5)];
}
- (void)moveX:(CGFloat)x y:(CGFloat)y side:(CGFloat)side {
    CGFloat left = MAX(0, MIN(self.original.width - side, round(x)));
    CGFloat top = MAX(0, MIN(self.original.height - side, round(y)));
    NSRect next = NSMakeRect(left, top, side, side);
    if (NSEqualRects(next, self.crop)) return;
    self.crop = next;
    self.needsDisplay = YES;
    if (self.changed) self.changed();
}
- (void)resizeCrop:(NSSlider *)slider {
    CGFloat side = round(slider.doubleValue);
    [self moveX:floor(NSMidX(self.crop)) - floor(side / 2)
              y:floor(NSMidY(self.crop)) - floor(side / 2) side:side];
}
- (void)mouseDown:(NSEvent *)event {
    [self.window makeFirstResponder:self];
    self.start = [self convertPoint:event.locationInWindow fromView:nil];
    self.anchor = self.crop.origin;
}
- (void)mouseDragged:(NSEvent *)event {
    NSPoint point = [self convertPoint:event.locationInWindow fromView:nil];
    CGFloat scale = self.original.width / MAX(1, NSWidth(FSSFit(self.original, self.bounds)));
    [self moveX:self.anchor.x + (point.x - self.start.x) * scale
              y:self.anchor.y + (point.y - self.start.y) * scale side:NSWidth(self.crop)];
}
- (void)keyDown:(NSEvent *)event {
    CGFloat step = event.modifierFlags & NSEventModifierFlagShift ? 10 : 1;
    NSPoint p = self.crop.origin;
    switch (event.keyCode) {
        case 123: p.x -= step; break;
        case 124: p.x += step; break;
        case 125: p.y += step; break;
        case 126: p.y -= step; break;
        default: [super keyDown:event]; return;
    }
    [self moveX:p.x y:p.y side:NSWidth(self.crop)];
}
@end

@interface FSSStickerGrid : NSView {
    CGImageSourceRef _animation;
    size_t _frame;
    NSInteger _hover;
}
@property (nonatomic, copy) NSArray<NSString *> *paths;
@property (nonatomic, strong) NSCache<NSString *, NSImage *> *thumbnails;
@property (nonatomic, strong) NSImage *moving;
@property (nonatomic, strong) NSTimer *timer;
@end

@implementation FSSStickerGrid
- (BOOL)isFlipped { return YES; }
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        _hover = -1;
        _thumbnails = [NSCache new];
        _thumbnails.countLimit = 25;
        NSTrackingAreaOptions options = NSTrackingInVisibleRect | NSTrackingActiveInKeyWindow |
            NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved;
        [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect options:options owner:self userInfo:nil]];
    }
    return self;
}
- (void)stopHover {
    [self.timer invalidate];
    self.timer = nil;
    self.moving = nil;
    if (_animation) { CFRelease(_animation); _animation = NULL; }
    _hover = -1;
    _frame = 0;
    self.needsDisplay = YES;
}
- (void)dealloc {
    [_timer invalidate];
    if (_animation) CFRelease(_animation);
}
- (void)viewWillMoveToWindow:(NSWindow *)window {
    if (!window) [self stopHover];
    [super viewWillMoveToWindow:window];
}
- (NSInteger)underPointer {
    NSPoint point = [self convertPoint:self.window.mouseLocationOutsideOfEventStream fromView:nil];
    if (!NSPointInRect(point, self.visibleRect)) return -1;
    CGFloat cell = NSWidth(self.bounds) / 5;
    NSInteger i = (NSInteger)(point.y / cell) * 5 + (NSInteger)(point.x / cell);
    return i >= 0 && i < (NSInteger)self.paths.count ? i : -1;
}
- (void)advance {
    if (!_animation || !self.window.isKeyWindow || [self underPointer] != _hover) {
        [self stopHover];
        return;
    }
    self.moving = FSSImage(_animation, _frame, 152);
    NSDictionary *meta = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(_animation, _frame, NULL));
    NSDictionary *webp = meta[(__bridge NSString *)kCGImagePropertyWebPDictionary];
    double delay = [webp[(__bridge NSString *)kCGImagePropertyWebPUnclampedDelayTime] doubleValue];
    _frame = (_frame + 1) % CGImageSourceGetCount(_animation);
    CGFloat cell = NSWidth(self.bounds) / 5;
    [self setNeedsDisplayInRect:NSMakeRect((_hover % 5) * cell, (_hover / 5) * cell, cell, cell)];
    __weak FSSStickerGrid *weak = self;
    self.timer = [NSTimer scheduledTimerWithTimeInterval:MAX(1.0 / 30, delay) repeats:NO
        block:^(NSTimer * __unused timer) { [weak advance]; }];
}
- (void)mouseEntered:(NSEvent *)event { [self mouseMoved:event]; }
- (void)mouseExited:(NSEvent *)event { [self stopHover]; }
- (void)mouseMoved:(NSEvent *)event {
    NSInteger i = [self underPointer];
    if (i == _hover) return;
    [self stopHover];
    if (i < 0) return;
    _hover = i;
    if (NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion) return;
    NSURL *url = [NSURL fileURLWithPath:self.paths[i]];
    _animation = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
    if (_animation && CGImageSourceGetCount(_animation) > 1) [self advance];
}
- (void)drawRect:(NSRect)dirty {
    CGFloat cell = NSWidth(self.bounds) / 5;
    NSInteger start = MAX(0, (NSInteger)floor(NSMinY(dirty) / cell) * 5);
    NSInteger end = MIN((NSInteger)self.paths.count, (NSInteger)ceil(NSMaxY(dirty) / cell) * 5);
    for (NSInteger i = start; i < end; i++) {
        NSRect box = NSMakeRect(i % 5 * cell, (i / 5) * cell, cell, cell);
        if (!NSIntersectsRect(box, self.visibleRect)) continue;
        NSString *path = self.paths[i];
        NSImage *image = (i == _hover ? self.moving : nil) ?: [self.thumbnails objectForKey:path];
        if (!image) {
            image = FSSStill(path, 152) ?: [NSImage imageWithSystemSymbolName:@"face.smiling" accessibilityDescription:nil];
            if (image) [self.thumbnails setObject:image forKey:path];
        }
        if (i == _hover) {
            [NSColor.quaternaryLabelColor setFill];
            [[NSBezierPath bezierPathWithRoundedRect:NSInsetRect(box, 2, 2) xRadius:8 yRadius:8] fill];
        }
        [image drawInRect:FSSFit(image.size, NSInsetRect(box, 6, 6)) fromRect:NSZeroRect
                operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil];
    }
}
@end

// A circle with an initial, for a chat that has no picture.
@interface FSSAvatar : NSView
@property (nonatomic, copy) NSString *initial;
@property (nonatomic, strong) NSImage *picture;
@property (nonatomic, strong) NSColor *tint;
@end

@implementation FSSAvatar
- (BOOL)isFlipped { return NO; }
- (void)drawRect:(NSRect)dirty {
    NSBezierPath *circle = [NSBezierPath bezierPathWithOvalInRect:self.bounds];
    if (self.picture) {
        [NSGraphicsContext saveGraphicsState];
        [circle addClip];
        [self.picture drawInRect:self.bounds fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
        [NSGraphicsContext restoreGraphicsState];
        return;
    }
    [(self.tint ?: NSColor.systemGrayColor) setFill];
    [circle fill];
    NSDictionary *attrs = @{NSFontAttributeName: [NSFont systemFontOfSize:14 weight:NSFontWeightSemibold],
                            NSForegroundColorAttributeName: NSColor.whiteColor};
    NSSize size = [self.initial sizeWithAttributes:attrs];
    [self.initial drawAtPoint:NSMakePoint(NSMidX(self.bounds) - size.width / 2, NSMidY(self.bounds) - size.height / 2)
               withAttributes:attrs];
}
- (BOOL)accessibilityElement { return NO; }
@end

@interface FSSRow : NSTableCellView
@property (nonatomic, strong) FSSAvatar *avatar;
@property (nonatomic, strong) NSTextField *title;
@property (nonatomic, strong) NSTextField *subtitle;
@property (nonatomic, strong) NSImageView *mark;
@property (nonatomic, strong) NSButton *actionButton;
@end

@implementation FSSRow
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        _avatar = [[FSSAvatar alloc] initWithFrame:NSMakeRect(8, (kRowHeight - 34) / 2, 34, 34)];
        _title = [NSTextField labelWithString:@""];
        _title.font = [NSFont systemFontOfSize:13 weight:NSFontWeightMedium];
        _title.lineBreakMode = NSLineBreakByTruncatingTail;
        _subtitle = [NSTextField labelWithString:@""];
        _subtitle.font = [NSFont systemFontOfSize:11];
        _subtitle.textColor = NSColor.secondaryLabelColor;
        _subtitle.lineBreakMode = NSLineBreakByTruncatingTail;
        _mark = [NSImageView new];
        _mark.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:17 weight:NSFontWeightRegular];
        _actionButton = [NSButton buttonWithTitle:@"" target:nil action:NULL];
        _actionButton.hidden = YES;
        for (NSView *v in @[_avatar, _title, _subtitle, _mark, _actionButton]) [self addSubview:v];
    }
    return self;
}
- (void)layout {
    [super layout];
    CGFloat w = self.bounds.size.width;
    CGFloat trailing = self.mark.hidden ? 8 : 38;
    if (!self.actionButton.hidden) {
        NSSize size = self.actionButton.fittingSize;
        trailing = size.width + 12;
        self.actionButton.frame = NSMakeRect(w - size.width - 6, (kRowHeight - size.height) / 2, size.width, size.height);
    }
    CGFloat textX = self.avatar.hidden ? 8 : 50, textW = MAX(10, w - textX - trailing);
    BOOL two = self.subtitle.stringValue.length > 0;
    self.title.frame = NSMakeRect(textX, two ? 25 : 16, textW, 17);
    self.subtitle.frame = NSMakeRect(textX, 7, textW, 15);
    self.subtitle.hidden = !two;
    self.mark.frame = NSMakeRect(w - 32, (kRowHeight - 22) / 2, 22, 22);
}
@end

@interface FSSChip : NSButton
@end
@implementation FSSChip
- (void)drawRect:(NSRect)dirty {
    NSBezierPath *pill = [NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:NSHeight(self.bounds) / 2
                                                         yRadius:NSHeight(self.bounds) / 2];
    [[NSColor.controlAccentColor colorWithAlphaComponent:self.highlighted ? 0.32 : 0.18] setFill];
    [pill fill];
    [super drawRect:dirty];
}
@end

// The people chosen so far, one removable chip each, wrapped over two lines
// kept free from the start so that choosing never moves the list.
@interface FSSChips : NSView
@property (nonatomic, copy) NSArray *items;
@property (nonatomic, copy) void (^remove)(NSString *id);
@end
static CGFloat const kChipHeight = 24;
static CGFloat const kChipGap = 6;
static CGFloat const kChipsHeight = 2 * kChipHeight + kChipGap;
@implementation FSSChips
- (BOOL)isFlipped { return YES; }
- (void)pressed:(NSButton *)chip { if (self.remove) self.remove(chip.identifier); }
- (void)show:(NSArray *)items hint:(NSString *)hint {
    if (self.items && [self.items isEqual:items]) return;
    BOOL added = items.count > self.items.count;
    self.items = items;
    for (NSView *old in self.subviews.copy) [old removeFromSuperview];
    CGFloat width = self.bounds.size.width, x = 0, y = 0;
    if (!items.count) {
        NSTextField *label = [NSTextField labelWithString:hint];
        label.font = [NSFont systemFontOfSize:12];
        label.textColor = NSColor.secondaryLabelColor;
        label.frame = NSMakeRect(2, 4, width - 4, 16);
        [self addSubview:label];
    }
    // Three to a line at the longest, so five always fit.
    CGFloat most = floor((width - 2 * kChipGap) / 3);
    for (NSDictionary *item in items) {
        FSSChip *chip = [FSSChip buttonWithTitle:item[@"title"] target:self action:@selector(pressed:)];
        chip.bordered = NO;
        chip.contentTintColor = NSColor.labelColor;
        chip.font = [NSFont systemFontOfSize:12 weight:NSFontWeightMedium];
        chip.image = [NSImage imageWithSystemSymbolName:@"xmark.circle.fill" accessibilityDescription:nil];
        chip.imagePosition = NSImageTrailing;
        chip.lineBreakMode = NSLineBreakByTruncatingTail;
        chip.identifier = item[@"id"];
        chip.toolTip = item[@"remove"];
        chip.accessibilityLabel = item[@"remove"];
        CGFloat w = MIN(most, ceil(chip.fittingSize.width) + 16);
        if (x > 0 && x + w > width) { x = 0; y += kChipHeight + kChipGap; }
        chip.frame = NSMakeRect(x, y, w, kChipHeight);
        [self addSubview:chip];
        x += w + kChipGap;
    }
    [self setFrameSize:NSMakeSize(width, MAX(kChipsHeight, y + kChipHeight))];
    if (added) [self scrollRectToVisible:NSMakeRect(0, y, width, kChipHeight)];
}
@end

// A table that toggles the highlighted row with the space bar. In a list to
// choose from, a click belongs to the person under the press, even if the list
// changes before the release.
@interface FSSTable : NSTableView
@property (nonatomic, copy) void (^toggle)(NSInteger row);
@property (nonatomic, copy) NSString *(^person)(NSInteger row);
@property (nonatomic, copy) void (^picked)(NSString *id);
@end
@implementation FSSTable
- (void)mouseDown:(NSEvent *)event {
    if (!self.person) { [super mouseDown:event]; return; }
    NSInteger row = [self rowAtPoint:[self convertPoint:event.locationInWindow fromView:nil]];
    if (row < 0) return;
    NSString *pressed = self.person(row);
    NSRect place = [self convertRect:[self rectOfRow:row] toView:nil];
    [self.window makeFirstResponder:self];
    [self selectRowIndexes:[NSIndexSet indexSetWithIndex:row] byExtendingSelection:NO];
    NSEvent *up = [self.window nextEventMatchingMask:NSEventMaskLeftMouseUp untilDate:NSDate.distantFuture
                                              inMode:NSEventTrackingRunLoopMode dequeue:YES];
    if (up && NSPointInRect(up.locationInWindow, place)) self.picked(pressed);
}
- (void)keyDown:(NSEvent *)event {
    if ([event.characters isEqualToString:@" "] && self.selectedRow >= 0) {
        if (self.toggle) self.toggle(self.selectedRow);
        return;
    }
    [super keyDown:event];
}
@end

@interface FSSController : NSObject <NSTextFieldDelegate, NSSearchFieldDelegate, NSTableViewDataSource, NSTableViewDelegate>
@property (nonatomic, strong) NSAlert *alert;
@property (nonatomic, strong) FSSCrop *crop;
@property (nonatomic, weak) NSWindow *parent;
@property (nonatomic, assign) FSSNotify notify;
@property (nonatomic, copy) NSString *key;
@property (nonatomic, copy) NSString *last;
@property (nonatomic, strong) NSArray<NSButton *> *buttons;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSTextField *> *fields;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSDatePicker *> *dates;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSButton *> *checks;
@property (nonatomic, strong) NSStackView *accessory;
@property (nonatomic, strong) NSTextField *errorLabel;
@property (nonatomic, strong) NSTextField *statusLabel;
@property (nonatomic, strong) NSProgressIndicator *spinner;
@property (nonatomic, strong) NSTextField *noteLabel;
@property (nonatomic, strong) NSSearchField *search;
@property (nonatomic, strong) FSSTable *table;
@property (nonatomic, strong) FSSChips *chips;
@property (nonatomic, strong) NSScrollView *scroll;
@property (nonatomic, strong) NSTextField *emptyLabel;
@property (nonatomic, strong) NSArray<NSDictionary *> *rows;
@property (nonatomic, copy) NSString *rowAction;
@property (nonatomic, assign) BOOL clearOnPick;
@property (nonatomic, strong) NSImage *originalIcon;
@property (nonatomic, strong) NSLayoutConstraint *listHeight;
@property (nonatomic, strong) NSCache<NSString *, NSImage *> *pictures;
@property (nonatomic, strong) id monitor;
@property (nonatomic, assign) BOOL closing;
@property (nonatomic, assign) NSInteger cancelIndex;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSNumber *> *generations;
@end

static FSSController *sheet;

static NSString *str(id value) { return [value isKindOfClass:NSString.class] ? value : @""; }

@implementation FSSController

- (void)send:(NSDictionary *)event {
    if (!self.notify) return;
    NSMutableDictionary *full = [event mutableCopy];
    full[@"key"] = self.key ?: @"";
    NSMutableDictionary *values = [NSMutableDictionary new];
    for (NSString *k in self.fields) values[k] = self.fields[k].stringValue ?: @"";
    for (NSString *k in self.dates)
        values[k] = [NSString stringWithFormat:@"%lld", (long long)self.dates[k].dateValue.timeIntervalSince1970];
    full[@"fields"] = values;
    if (self.crop) {
        NSRect crop = self.crop.crop;
        full[@"crop"] = @[@(llround(crop.origin.x)), @(llround(crop.origin.y)), @(llround(NSWidth(crop)))];
    }
    NSMutableDictionary *checks = [NSMutableDictionary new];
    for (NSString *k in self.checks) checks[k] = @(self.checks[k].state == NSControlStateValueOn);
    full[@"checks"] = checks;
    if (self.search) full[@"search"] = self.search.stringValue ?: @"";
    NSData *data = [NSJSONSerialization dataWithJSONObject:full options:0 error:nil];
    if (data) self.notify(data.bytes, data.length);
}

- (void)pressed:(NSButton *)button {
    [self send:@{@"kind": @"button", @"index": @(button.tag)}];
}

- (void)removeField:(NSButton *)button {
    [self send:@{@"kind": @"remove", @"row": button.identifier}];
}

- (void)dateChanged:(NSDatePicker *)picker {
    [self send:@{@"kind": @"change"}];
}

- (void)checkChanged:(NSButton *)box {
    [self send:@{@"kind": @"change"}];
}

- (void)controlTextDidChange:(NSNotification *)note {
    NSTextField *field = note.object;
    if (field == self.search) [self send:@{@"kind": @"search"}];
    else [self send:@{@"kind": @"change"}];
}

- (NSTextField *)wrapping:(NSString *)text font:(NSFont *)font colour:(NSColor *)colour {
    NSTextField *label = [NSTextField wrappingLabelWithString:text];
    label.font = font;
    label.textColor = colour;
    label.selectable = NO;
    label.preferredMaxLayoutWidth = kAccessoryWidth;
    return label;
}

- (NSImage *)pictureAt:(NSString *)path {
    if (!path.length) return nil;
    NSImage *image = [self.pictures objectForKey:path];
    if (!image) {
        image = [[NSImage alloc] initWithContentsOfFile:path];
        if (image) [self.pictures setObject:image forKey:path];
    }
    return image;
}

// Builds the alert for `spec` and shows it on the parent window.
- (void)build:(NSDictionary *)spec {
    NSAlert *alert = [NSAlert new];
    self.alert = alert;
    self.crop = nil;
    self.originalIcon = alert.icon;
    alert.messageText = str(spec[@"title"]);
    NSArray *paragraphs = spec[@"paragraphs"];
    NSArray *fields = spec[@"fields"];
    NSArray *checks = spec[@"checks"];
    NSDictionary *picker = [spec[@"picker"] isKindOfClass:NSDictionary.class] ? spec[@"picker"] : nil;
    NSDictionary *maker = spec[@"maker"];
    NSArray *stickers = spec[@"stickers"];
    BOOL form = maker || stickers.count || fields.count || checks.count || picker || str(spec[@"error"]).length || str(spec[@"busy"]).length;
    // A confirmation is plain text; a form keeps its paragraphs in the
    // accessory so that the wrapped lines match its width.
    if (!form) alert.informativeText = [paragraphs componentsJoinedByString:@"\n\n"];
    self.fields = [NSMutableDictionary new];
    self.dates = [NSMutableDictionary new];
    self.generations = [NSMutableDictionary new];
    self.checks = [NSMutableDictionary new];
    self.search = nil;
    self.table = nil;

    NSMutableArray<NSButton *> *buttons = [NSMutableArray new];
    NSArray *specs = spec[@"buttons"];
    self.cancelIndex = -1;
    NSInteger defaultIndex = -1;
    for (NSUInteger i = 0; i < specs.count; i++) {
        NSDictionary *b = specs[i];
        NSButton *button = [alert addButtonWithTitle:str(b[@"title"])];
        button.target = self;
        button.action = @selector(pressed:);
        button.tag = i;
        NSString *role = str(b[@"role"]);
        if ([role isEqual:@"destructive"]) {
            if (@available(macOS 11.0, *)) button.hasDestructiveAction = YES;
            button.keyEquivalent = @"";
        }
        if ([role isEqual:@"cancel"]) self.cancelIndex = i;
        if ([role isEqual:@"primary"]) defaultIndex = i;
        [buttons addObject:button];
    }
    // The first button NSAlert adds takes Return. A confirmation of something
    // destructive gives it to Cancel instead, so a stray key destroys nothing.
    BOOL destructive = NO;
    for (NSDictionary *b in specs) if ([str(b[@"role"]) isEqual:@"destructive"]) destructive = YES;
    if (destructive && self.cancelIndex >= 0) {
        for (NSButton *b in buttons) b.keyEquivalent = @"";
        buttons[self.cancelIndex].keyEquivalent = @"\r";
    } else if (defaultIndex >= 0) {
        for (NSButton *b in buttons) b.keyEquivalent = @"";
        buttons[defaultIndex].keyEquivalent = @"\r";
    }
    self.buttons = buttons;

    if (form) {
        CGFloat width = picker ? kPickerWidth : kAccessoryWidth;
        NSStackView *stack = [NSStackView stackViewWithViews:@[]];
        stack.orientation = NSUserInterfaceLayoutOrientationVertical;
        stack.alignment = NSLayoutAttributeLeading;
        stack.spacing = 8;
        stack.translatesAutoresizingMaskIntoConstraints = NO;
        for (NSString *p in paragraphs) {
            NSTextField *label = [self wrapping:p font:[NSFont systemFontOfSize:NSFont.smallSystemFontSize + 1]
                                         colour:NSColor.secondaryLabelColor];
            label.preferredMaxLayoutWidth = width;
            [stack addArrangedSubview:label];
            [label.widthAnchor constraintEqualToConstant:width].active = YES;
        }
        if (maker) {
            CGFloat h = MIN(300, MAX(96, self.parent.contentView.bounds.size.height - 420));
            FSSCrop *canvas = [[FSSCrop alloc] initWithFrame:NSMakeRect(0, 0, width, h)];
            canvas.original = NSMakeSize(MAX(1, [maker[@"width"] doubleValue]), MAX(1, [maker[@"height"] doubleValue]));
            NSArray *crop = maker[@"crop"];
            canvas.crop = NSMakeRect([crop[0] doubleValue], [crop[1] doubleValue], [crop[2] doubleValue], [crop[2] doubleValue]);
            canvas.image = FSSStill(str(maker[@"source"]), ceil(width * self.parent.backingScaleFactor));
            canvas.accessibilityLabel = alert.messageText;
            canvas.accessibilityRole = NSAccessibilityImageRole;
            [canvas setAccessibilityElement:YES];
            self.crop = canvas;
            __weak FSSController *weak = self;
            canvas.changed = ^{ [weak send:@{@"kind": @"change"}]; };
            [stack addArrangedSubview:canvas];
            [canvas.widthAnchor constraintEqualToConstant:width].active = YES;
            [canvas.heightAnchor constraintEqualToConstant:h].active = YES;
            CGFloat side = MIN(canvas.original.width, canvas.original.height);
            NSSlider *slider = [NSSlider sliderWithValue:NSWidth(canvas.crop) minValue:MAX(1, floor(side/8))
                                                maxValue:side target:canvas action:@selector(resizeCrop:)];
            slider.accessibilityLabel = str(maker[@"size_label"]);
            NSTextField *label = [NSTextField labelWithString:slider.accessibilityLabel];
            NSStackView *row = [NSStackView stackViewWithViews:@[label, slider]];
            [stack addArrangedSubview:row];
            [row.widthAnchor constraintEqualToConstant:width].active = YES;
        }
        if (stickers.count) {
            CGFloat w = width - 16;
            CGFloat h = ceil(stickers.count / 5.0) * w / 5;
            FSSStickerGrid *grid = [[FSSStickerGrid alloc] initWithFrame:NSMakeRect(0, 0, w, h)];
            grid.paths = stickers;
            grid.accessibilityLabel = alert.messageText;
            NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSZeroRect];
            scroll.drawsBackground = NO;
            scroll.hasVerticalScroller = YES;
            scroll.documentView = grid;
            [stack addArrangedSubview:scroll];
            [scroll.widthAnchor constraintEqualToConstant:width].active = YES;
            CGFloat limit = MIN(320, MAX(96, self.parent.contentView.bounds.size.height - 320));
            [scroll.heightAnchor constraintEqualToConstant:MIN(limit, h)].active = YES;
        }
        if (picker) {
            if (str(picker[@"placeholder"]).length) {
                NSSearchField *search = [[NSSearchField alloc] initWithFrame:NSMakeRect(0, 0, width, 24)];
                search.placeholderString = str(picker[@"placeholder"]);
                search.stringValue = str(picker[@"search"]);
                search.delegate = self;
                search.sendsSearchStringImmediately = YES;
                self.search = search;
                [stack addArrangedSubview:search];
                [search.widthAnchor constraintEqualToConstant:width].active = YES;
            }
            self.rowAction = str(picker[@"action"]);
            self.clearOnPick = [picker[@"clear_on_pick"] boolValue];
            FSSTable *table = [[FSSTable alloc] initWithFrame:NSZeroRect];
            NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:@"row"];
            column.width = width - 4;
            [table addTableColumn:column];
            table.headerView = nil;
            table.backgroundColor = NSColor.clearColor;
            table.rowHeight = kRowHeight;
            table.intercellSpacing = NSMakeSize(0, 0);
            table.dataSource = self;
            table.delegate = self;
            table.target = self;
            table.allowsEmptySelection = YES;
            table.style = NSTableViewStyleInset;
            __weak FSSController *weak = self;
            table.toggle = ^(NSInteger row) { [weak toggleRow:row]; };
            if (self.search) {
                table.person = ^NSString *(NSInteger row) { return str(weak.rows[row][@"id"]); };
                table.picked = ^(NSString *id) { [weak toggleRow:[weak rowOf:id]]; };
            }
            self.table = table;
            NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, width, 300)];
            scroll.documentView = table;
            scroll.hasVerticalScroller = YES;
            scroll.drawsBackground = NO;
            scroll.borderType = NSNoBorder;
            scroll.translatesAutoresizingMaskIntoConstraints = NO;
            self.scroll = scroll;
            [stack addArrangedSubview:scroll];
            [scroll.widthAnchor constraintEqualToConstant:width].active = YES;
            self.listHeight = [scroll.heightAnchor constraintEqualToConstant:300];
            self.listHeight.active = YES;
            self.emptyLabel = [self wrapping:@"" font:[NSFont systemFontOfSize:13] colour:NSColor.secondaryLabelColor];
            self.emptyLabel.alignment = NSTextAlignmentCenter;
            if (self.search) {
                // Over the list, which keeps its height with nobody in it.
                self.emptyLabel.translatesAutoresizingMaskIntoConstraints = NO;
                [scroll addSubview:self.emptyLabel];
                [self.emptyLabel.centerYAnchor constraintEqualToAnchor:scroll.centerYAnchor].active = YES;
                [self.emptyLabel.centerXAnchor constraintEqualToAnchor:scroll.centerXAnchor].active = YES;
            } else {
                [stack addArrangedSubview:self.emptyLabel];
            }
            [self.emptyLabel.widthAnchor constraintEqualToConstant:width].active = YES;
            if ([picker[@"chosen"] isKindOfClass:NSDictionary.class]) {
                self.chips = [[FSSChips alloc] initWithFrame:NSMakeRect(0, 0, width, kChipsHeight)];
                self.chips.remove = ^(NSString *id) { [weak send:@{@"kind": @"toggle", @"row": id}]; };
                NSScrollView *chosen = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, width, kChipsHeight)];
                chosen.documentView = self.chips;
                chosen.hasVerticalScroller = YES;
                chosen.autohidesScrollers = YES;
                chosen.scrollerStyle = NSScrollerStyleOverlay;
                chosen.drawsBackground = NO;
                chosen.translatesAutoresizingMaskIntoConstraints = NO;
                [stack addArrangedSubview:chosen];
                [chosen.widthAnchor constraintEqualToConstant:width].active = YES;
                [chosen.heightAnchor constraintEqualToConstant:kChipsHeight].active = YES;
            }
        }
        // Keep a twelve-option poll usable on a short display. Scroll only
        // the editable fields, leaving validation, Cancel and Send visible.
        NSStackView *inputs = stack;
        CGFloat fieldWidth = width;
        if (fields.count > 4) {
            inputs = [NSStackView stackViewWithViews:@[]];
            inputs.orientation = NSUserInterfaceLayoutOrientationVertical;
            inputs.alignment = NSLayoutAttributeLeading;
            inputs.spacing = 8;
            fieldWidth -= 18;
        }
        for (NSDictionary *f in fields) {
            if ([f[@"date"] boolValue]) {
                NSDatePicker *date = [[NSDatePicker alloc] initWithFrame:NSMakeRect(0, 0, width, 24)];
                date.datePickerStyle = NSDatePickerStyleTextFieldAndStepper;
                date.datePickerElements = NSDatePickerElementFlagYearMonthDay | NSDatePickerElementFlagHourMinute;
                if (@available(macOS 10.15.4, *)) date.presentsCalendarOverlay = YES;
                date.dateValue = [NSDate dateWithTimeIntervalSince1970:str(f[@"initial"]).doubleValue];
                date.target = self;
                date.action = @selector(dateChanged:);
                date.accessibilityLabel = str(f[@"placeholder"]);
                self.dates[str(f[@"id"])] = date;
                [inputs addArrangedSubview:date];
                continue;
            }
            BOOL secure = [f[@"secure"] boolValue];
            NSTextField *field = secure ? [[NSSecureTextField alloc] initWithFrame:NSMakeRect(0, 0, width, 24)]
                                        : [[NSTextField alloc] initWithFrame:NSMakeRect(0, 0, width, 24)];
            field.placeholderString = str(f[@"placeholder"]);
            field.stringValue = str(f[@"initial"]);
            field.delegate = self;
            field.usesSingleLineMode = YES;
            field.lineBreakMode = NSLineBreakByTruncatingTail;
            if ([f[@"multiline"] boolValue]) {
                field.usesSingleLineMode = NO;
                field.lineBreakMode = NSLineBreakByWordWrapping;
                field.cell.wraps = YES;
                field.cell.scrollable = NO;
                [field.heightAnchor constraintEqualToConstant:96].active = YES;
            }
            field.accessibilityLabel = str(f[@"placeholder"]);
            self.fields[str(f[@"id"])] = field;
            self.generations[str(f[@"id"])] = f[@"generation"] ?: @0;
            NSString *prefix = str(f[@"prefix"]);
            if (str(f[@"remove"]).length) {
                NSButton *remove = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:@"minus.circle"
                    accessibilityDescription:str(f[@"remove"])] target:self action:@selector(removeField:)];
                remove.bordered = NO;
                remove.identifier = str(f[@"id"]);
                remove.toolTip = str(f[@"remove"]);
                remove.accessibilityLabel = [NSString stringWithFormat:@"%@ %@", remove.toolTip, field.placeholderString];
                [remove.widthAnchor constraintEqualToConstant:24].active = YES;
                NSStackView *row = [NSStackView stackViewWithViews:@[field, remove]];
                row.spacing = 4;
                [inputs addArrangedSubview:row];
                [field.widthAnchor constraintEqualToConstant:fieldWidth - 28].active = YES;
            } else if (prefix.length) {
                NSTextField *plus = [NSTextField labelWithString:prefix];
                plus.font = [NSFont systemFontOfSize:13 weight:NSFontWeightSemibold];
                plus.textColor = NSColor.secondaryLabelColor;
                NSStackView *row = [NSStackView stackViewWithViews:@[plus, field]];
                row.spacing = 4;
                [inputs addArrangedSubview:row];
                [field.widthAnchor constraintEqualToConstant:fieldWidth - 14].active = YES;
            } else {
                [inputs addArrangedSubview:field];
                [field.widthAnchor constraintEqualToConstant:fieldWidth].active = YES;
            }
        }
        if (inputs != stack) {
            NSSize size = inputs.fittingSize;
            inputs.frame = NSMakeRect(0, 0, fieldWidth, size.height);
            NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSZeroRect];
            scroll.drawsBackground = NO;
            scroll.documentView = inputs;
            scroll.hasVerticalScroller = YES;
            scroll.translatesAutoresizingMaskIntoConstraints = NO;
            [stack addArrangedSubview:scroll];
            [scroll.widthAnchor constraintEqualToConstant:width].active = YES;
            CGFloat limit = MIN(300, MAX(96, self.parent.contentView.bounds.size.height - 340));
            [scroll.heightAnchor constraintEqualToConstant:MIN(limit, size.height)].active = YES;
        }
        // Fields that share a line (a first name and a surname) are not
        // needed. Each gets a separate row in the narrow sheet.
        for (NSDictionary *c in checks) {
            NSButton *box = [NSButton checkboxWithTitle:str(c[@"title"]) target:self action:@selector(checkChanged:)];
            box.state = [c[@"value"] boolValue] ? NSControlStateValueOn : NSControlStateValueOff;
            self.checks[str(c[@"id"])] = box;
            [stack addArrangedSubview:box];
        }
        self.errorLabel = [self wrapping:@"" font:[NSFont systemFontOfSize:12] colour:NSColor.systemRedColor];
        self.errorLabel.hidden = YES;
        [stack addArrangedSubview:self.errorLabel];
        [self.errorLabel.widthAnchor constraintEqualToConstant:width].active = YES;
        self.statusLabel = [self wrapping:@"" font:[NSFont systemFontOfSize:12] colour:NSColor.secondaryLabelColor];
        self.spinner = [NSProgressIndicator new];
        self.spinner.style = NSProgressIndicatorStyleSpinning;
        self.spinner.controlSize = NSControlSizeSmall;
        self.spinner.displayedWhenStopped = NO;
        NSStackView *busy = [NSStackView stackViewWithViews:@[self.spinner, self.statusLabel]];
        busy.spacing = 6;
        busy.hidden = YES;
        busy.identifier = @"busy";
        [stack addArrangedSubview:busy];
        self.noteLabel = [self wrapping:@"" font:[NSFont systemFontOfSize:12] colour:NSColor.secondaryLabelColor];
        self.noteLabel.hidden = YES;
        [stack addArrangedSubview:self.noteLabel];
        [self.noteLabel.widthAnchor constraintEqualToConstant:width].active = YES;
        // A limit adds a second line: leave it room, so the rows stay put.
        if (self.chips) [self.noteLabel.heightAnchor constraintEqualToConstant:32].active = YES;
        self.accessory = stack;
        alert.accessoryView = stack;
    }
    [self update:spec];
    NSSize fit = self.accessory.fittingSize;
    if (self.accessory) self.accessory.frame = NSMakeRect(0, 0, MAX(fit.width, 10), fit.height);
    [alert layout];
    NSString *first = nil;
    for (NSDictionary *f in fields) { first = str(f[@"id"]); break; }
    __weak FSSController *weak = self;
    [alert beginSheetModalForWindow:self.parent completionHandler:^(NSModalResponse __unused r) {
        FSSController *me = weak;
        if (me && !me.closing && me.alert == alert) {
            me.alert = nil;
            [me send:@{@"kind": @"close"}];
        }
    }];
    if (self.search) [alert.window makeFirstResponder:self.search];
    else if (first) [alert.window makeFirstResponder:self.fields[first]];
    self.monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^NSEvent *(NSEvent *event) {
        FSSController *me = weak;
        if (!me || !me.alert || NSApp.keyWindow != me.alert.window) return event;
        BOOL escape = event.keyCode == 53;
        BOOL period = (event.modifierFlags & NSEventModifierFlagCommand) && [event.charactersIgnoringModifiers isEqual:@"."];
        if (escape || period) {
            [me send:@{@"kind": @"cancel"}];
            return nil;
        }
        return event;
    }];
}

// Applies what can change while the sheet is up: texts, which buttons work,
// the status line and the list.
- (void)update:(NSDictionary *)spec {
    self.alert.icon = [self pictureAt:str(spec[@"icon"])] ?: self.originalIcon;
    NSArray *specs = spec[@"buttons"];
    for (NSUInteger i = 0; i < specs.count && i < self.buttons.count; i++) {
        NSDictionary *b = specs[i];
        self.buttons[i].title = str(b[@"title"]);
        self.buttons[i].enabled = [b[@"enabled"] boolValue];
    }
    for (NSDictionary *c in spec[@"checks"]) {
        self.checks[str(c[@"id"])].enabled = [c[@"enabled"] boolValue];
    }
    // A field whose generation moved is emptied (or reset) by Rust.
    for (NSDictionary *f in spec[@"fields"]) {
        NSString *id = str(f[@"id"]);
        NSTextField *field = self.fields[id];
        field.enabled = ![f[@"disabled"] boolValue];
        if (str(f[@"remove"]).length) {
            for (NSView *sibling in field.superview.subviews) {
                if ([sibling isKindOfClass:NSButton.class]) ((NSButton *)sibling).enabled = field.enabled;
            }
        }
        NSNumber *generation = f[@"generation"] ?: @0;
        if (self.fields[id] && ![self.generations[id] isEqual:generation]) {
            self.generations[id] = generation;
            self.fields[id].stringValue = str(f[@"initial"]);
        }
    }
    NSString *error = str(spec[@"error"]);
    self.errorLabel.stringValue = error;
    self.errorLabel.hidden = error.length == 0;
    NSString *busy = str(spec[@"busy"]);
    self.statusLabel.stringValue = busy;
    for (NSView *v in self.accessory.arrangedSubviews)
        if ([v.identifier isEqual:@"busy"]) v.hidden = busy.length == 0;
    if (busy.length) [self.spinner startAnimation:nil]; else [self.spinner stopAnimation:nil];
    NSString *note = str(spec[@"note"]);
    self.noteLabel.stringValue = note;
    self.noteLabel.hidden = note.length == 0 && !self.chips;
    NSDictionary *picker = [spec[@"picker"] isKindOfClass:NSDictionary.class] ? spec[@"picker"] : nil;
    if (picker) {
        NSArray *rows = picker[@"rows"], *old = self.rows;
        // The highlight and a keyboard's place belong to a person.
        NSInteger selected = self.table.selectedRow;
        NSString *person = selected >= 0 && selected < (NSInteger)old.count ? str(old[selected][@"id"]) : nil;
        self.rows = rows;
        if (self.chips) [self.chips show:picker[@"chosen"][@"items"] hint:str(picker[@"chosen"][@"hint"])];
        NSString *empty = str(picker[@"empty"]);
        self.emptyLabel.stringValue = rows.count ? @"" : empty;
        self.emptyLabel.hidden = rows.count > 0 || !empty.length;
        if (!self.search) {
            CGFloat limit = MIN(300, MAX(96, self.parent.contentView.bounds.size.height - 345));
            self.listHeight.constant = MIN(limit, rows.count * kRowHeight + 12);
            self.scroll.hidden = !rows.count;
        }
        if (![rows isEqual:old]) {
            [self.table reloadData];
            NSInteger row = person ? [self rowOf:person] : -1;
            if (row < 0) [self.table deselectAll:nil];
            else if (row != self.table.selectedRow)
                [self.table selectRowIndexes:[NSIndexSet indexSetWithIndex:row] byExtendingSelection:NO];
        }
    }
    if (self.accessory && self.alert.window.isVisible) {
        [self.accessory layoutSubtreeIfNeeded];
        NSSize fit = self.accessory.fittingSize;
        if (!NSEqualSizes(fit, self.accessory.frame.size)) {
            self.accessory.frame = NSMakeRect(0, 0, fit.width, fit.height);
            [self.alert layout];
        }
    }
}

- (NSInteger)numberOfRowsInTableView:(NSTableView *)tableView { return self.rows.count; }

- (NSView *)tableView:(NSTableView *)tableView viewForTableColumn:(NSTableColumn *)column row:(NSInteger)index {
    FSSRow *row = [tableView makeViewWithIdentifier:@"row" owner:self];
    if (!row) {
        row = [[FSSRow alloc] initWithFrame:NSMakeRect(0, 0, column.width, kRowHeight)];
        row.identifier = @"row";
    }
    NSDictionary *d = self.rows[index];
    row.title.stringValue = str(d[@"title"]);
    row.subtitle.stringValue = str(d[@"subtitle"]);
    NSString *seed = str(d[@"seed"]);
    NSUInteger hash = seed.hash;
    row.avatar.tint = [NSColor colorWithHue:(hash % 360) / 360.0 saturation:0.55 brightness:0.72 alpha:1];
    NSString *name = str(d[@"title"]);
    row.avatar.initial = name.length ? [[name substringToIndex:[name rangeOfComposedCharacterSequenceAtIndex:0].length] uppercaseString] : @"";
    row.avatar.picture = [self pictureAt:str(d[@"avatar"])];
    row.avatar.needsDisplay = YES;
    BOOL checked = [d[@"checked"] boolValue];
    BOOL enabled = [d[@"enabled"] boolValue];
    row.mark.image = [NSImage imageWithSystemSymbolName:checked ? @"checkmark.circle.fill" : @"circle" accessibilityDescription:nil];
    row.mark.contentTintColor = checked ? NSColor.controlAccentColor : NSColor.tertiaryLabelColor;
    row.mark.hidden = !self.search;
    row.avatar.hidden = !seed.length;
    row.actionButton.hidden = !self.rowAction.length;
    if (self.rowAction.length) {
        row.actionButton.title = self.rowAction;
        row.actionButton.enabled = enabled;
        row.actionButton.target = self;
        row.actionButton.action = @selector(activateRow:);
        row.actionButton.accessibilityLabel = [NSString stringWithFormat:@"%@ %@", self.rowAction, name];
    }
    row.alphaValue = !self.search || enabled || checked ? 1 : 0.45;
    row.toolTip = name;
    row.accessibilityLabel = row.subtitle.stringValue.length
        ? [NSString stringWithFormat:@"%@, %@", name, row.subtitle.stringValue] : name;
    row.accessibilityRole = self.search ? NSAccessibilityCheckBoxRole : NSAccessibilityGroupRole;
    row.accessibilityValue = self.search ? @(checked) : nil;
    [row setNeedsLayout:YES];
    return row;
}

- (void)toggleRow:(NSInteger)index {
    if (index < 0 || index >= (NSInteger)self.rows.count) return;
    NSDictionary *d = self.rows[index];
    if (![d[@"enabled"] boolValue] && ![d[@"checked"] boolValue]) return;
    [self send:@{@"kind": @"toggle", @"row": str(d[@"id"])}];
    if (self.clearOnPick && ![d[@"checked"] boolValue]) {
        self.search.stringValue = @"";
        [self.alert.window makeFirstResponder:self.search];
    }
}

- (void)activateRow:(NSButton *)button { [self toggleRow:[self.table rowForView:button]]; }

- (NSInteger)rowOf:(NSString *)id {
    for (NSUInteger i = 0; i < self.rows.count; i++)
        if ([str(self.rows[i][@"id"]) isEqual:id]) return (NSInteger)i;
    return -1;
}

- (void)dismiss {
    if (self.monitor) { [NSEvent removeMonitor:self.monitor]; self.monitor = nil; }
    NSAlert *alert = self.alert;
    self.alert = nil;
    self.closing = YES;
    if (alert) {
        if (alert.window.sheetParent) [alert.window.sheetParent endSheet:alert.window];
        [alert.window orderOut:nil];
    }
    self.closing = NO;
    self.rows = nil;
    self.originalIcon = nil;
    self.listHeight = nil;
    self.scroll = nil;
    self.emptyLabel = nil;
    self.rowAction = nil;
    self.crop = nil;
    self.accessory = nil;
    self.table = nil;
    self.chips = nil;
    self.search = nil;
    self.buttons = @[];
    self.fields = nil;
    self.dates = nil;
    self.checks = nil;
    self.last = nil;
    self.key = nil;
}

@end

// Shows or updates the sheet. `json` describes the dialog; the same `key`
// keeps the sheet and updates it, a new one replaces it. Returns whether a
// sheet is up.
bool fs_sheet(void *host, const uint8_t *json, size_t len, FSSNotify notify) {
    NSView *view = (__bridge NSView *)host;
    if (!view.window) return false;
    NSData *data = [NSData dataWithBytes:json length:len];
    NSString *text = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
    if (!sheet) { sheet = [FSSController new]; sheet.pictures = [NSCache new]; sheet.pictures.countLimit = 64; }
    if (sheet.alert && sheet.last && [sheet.last isEqual:text]) return YES;
    NSDictionary *spec = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if (![spec isKindOfClass:NSDictionary.class]) return sheet.alert != nil;
    sheet.notify = notify;
    NSString *key = str(spec[@"key"]);
    if (sheet.alert && ![sheet.key isEqual:key]) [sheet dismiss];
    if (!sheet.alert) {
        sheet.parent = view.window;
        sheet.key = key;
        [sheet build:spec];
    } else {
        [sheet update:spec];
    }
    sheet.last = text;
    return sheet.alert != nil;
}

void fs_sheet_hide(void) {
    if (sheet && sheet.alert) [sheet dismiss];
}

// For the demo's checks, with real controls. 1 reports the layout, 2 types
// into field `arg` ("15551234567"), 3 presses button `arg`, 4 clicks list row
// `arg`, 5 presses Escape through the window, 6 types into the search field.
bool fs_sheet_probe(int step, int arg, char *out, size_t cap) {
    if (!sheet || !sheet.alert) { snprintf(out, cap, "no sheet"); return false; }
    FSSController *s = sheet;
    switch (step) {
    case 2: {
        NSArray *keys = [s.fields.allKeys sortedArrayUsingSelector:@selector(compare:)];
        NSTextField *field = arg < (int)keys.count ? s.fields[keys[arg]] : nil;
        if (!field) { snprintf(out, cap, "no field"); return false; }
        [s.alert.window makeFirstResponder:field];
        field.stringValue = @"15551234567";
        [s controlTextDidChange:[NSNotification notificationWithName:NSControlTextDidChangeNotification object:field]];
        snprintf(out, cap, "typed into %s", [keys[arg] UTF8String]);
        return true;
    }
    case 3: {
        if (arg >= (int)s.buttons.count) { snprintf(out, cap, "no button"); return false; }
        NSButton *b = s.buttons[arg];
        snprintf(out, cap, "press %s enabled=%d", b.title.UTF8String, b.enabled);
        [b performClick:nil];
        return true;
    }
    case 4: {
        if (!s.table || arg >= (int)s.rows.count) { snprintf(out, cap, "no row"); return false; }
        [s toggleRow:arg];
        snprintf(out, cap, "toggled row %d", arg);
        return true;
    }
    case 5: {
        NSEvent *e = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:0 timestamp:0
            windowNumber:s.alert.window.windowNumber context:nil characters:@"\033" charactersIgnoringModifiers:@"\033"
            isARepeat:NO keyCode:53];
        [NSApp sendEvent:e];
        snprintf(out, cap, "escape sent key=%d", s.alert.window.isKeyWindow);
        return true;
    }
    case 6: {
        if (!s.search) { snprintf(out, cap, "no search"); return false; }
        [s.alert.window makeFirstResponder:s.search];
        s.search.stringValue = @"ma";
        [s controlTextDidChange:[NSNotification notificationWithName:NSControlTextDidChangeNotification object:s.search]];
        snprintf(out, cap, "searched");
        return true;
    }
    default: {
        NSWindow *w = s.alert.window;
        NSMutableString *names = [NSMutableString new];
        for (NSButton *b in s.buttons)
            [names appendFormat:@"[%@ en=%d def=%d des=%d] ", b.title, b.enabled, [b.keyEquivalent isEqual:@"\r"], b.hasDestructiveAction];
        snprintf(out, cap, "sheet %.0fx%.0f inside=%d key=%d sheet=%d rows=%lu fields=%lu %s",
                 w.frame.size.width, w.frame.size.height, NSContainsRect(s.parent.frame, w.frame),
                 w.isKeyWindow, w.sheetParent != nil, (unsigned long)s.rows.count,
                 (unsigned long)s.fields.count, names.UTF8String);
        return true;
    }
    }
}

// The sheet's pixels with its glass, premultiplied RGBA, for the demo's
// screenshots: the window server's own picture of the sheet window (an app may
// capture its own windows), else the view tree without the compositor's glass.
bool fs_sheet_snapshot(uint8_t **rgba, int *width, int *height, int *x, int *y) {
    if (!sheet || !sheet.alert || !sheet.parent) return false;
    NSWindow *win = sheet.alert.window;
    typedef CGImageRef (*CaptureFn)(CGRect, uint32_t, uint32_t, uint32_t);
    CaptureFn capture = (CaptureFn)dlsym(RTLD_DEFAULT, "CGWindowListCreateImage");
    CGImageRef image = capture ? capture(CGRectNull, 8 /* kCGWindowListOptionIncludingWindow */,
                                         (uint32_t)win.windowNumber, 1 | 8 /* bounds ignore framing, best resolution */) : NULL;
    if (image) {
        size_t w = CGImageGetWidth(image), h = CGImageGetHeight(image);
        size_t bytes = w * h * 4;
        uint8_t *buffer = calloc(1, bytes);
        CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
        CGContextRef context = CGBitmapContextCreate(buffer, w, h, 8, w * 4, space,
                                                     kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
        CGContextDrawImage(context, CGRectMake(0, 0, w, h), image);
        CGContextRelease(context);
        CGColorSpaceRelease(space);
        CGImageRelease(image);
        *rgba = buffer;
        *width = (int)w;
        *height = (int)h;
        CGFloat scale = sheet.parent.backingScaleFactor;
        NSRect pf = sheet.parent.frame, sf = win.frame;
        *x = (int)llround((NSMinX(sf) - NSMinX(pf)) * scale);
        *y = (int)llround((NSMaxY(pf) - NSMaxY(sf)) * scale);
        return true;
    }
    NSView *view = win.contentView;
    NSRect b = view.bounds;
    NSBitmapImageRep *rep = [view bitmapImageRepForCachingDisplayInRect:b];
    [view cacheDisplayInRect:b toBitmapImageRep:rep];
    NSBitmapImageRep *out = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:rep.pixelsWide
        pixelsHigh:rep.pixelsHigh bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
        colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:rep.pixelsWide * 4 bitsPerPixel:32];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:out];
    [rep drawInRect:NSMakeRect(0, 0, rep.pixelsWide, rep.pixelsHigh)];
    [NSGraphicsContext restoreGraphicsState];
    size_t bytes = rep.pixelsWide * rep.pixelsHigh * 4;
    *rgba = malloc(bytes);
    memcpy(*rgba, out.bitmapData, bytes);
    *width = (int)rep.pixelsWide;
    *height = (int)rep.pixelsHigh;
    CGFloat scale = sheet.parent.backingScaleFactor;
    NSRect pf = sheet.parent.frame, sf = win.frame;
    *x = (int)llround((NSMinX(sf) - NSMinX(pf)) * scale);
    *y = (int)llround((NSMaxY(pf) - NSMaxY(sf)) * scale);
    return true;
}

void fs_sheet_free(uint8_t *rgba) { free(rgba); }
