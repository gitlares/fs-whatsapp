// The inspector shares one AppKit scroll view across contact, media,
// administrative and notes pages. Rust resolves the events from each page.
#import <Cocoa/Cocoa.h>
#import <ImageIO/ImageIO.h>

typedef void (*FSINotify)(const uint8_t *id, size_t len);

static CGFloat const kMargin = 14;
extern void *fs_info_control(const void *, double, FSINotify);

static NSView *controlView(NSDictionary *spec, CGFloat width, FSINotify notify) {
    return CFBridgingRelease(fs_info_control((__bridge const void *)spec, width, notify));
}

// Never decode a full-resolution photo for a 110-point tile.
static NSImage *thumbnail(CGImageSourceRef source, NSUInteger pixels) {
    if (!source) return nil;
    NSDictionary *options = @{
        (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
        (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
        (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @(pixels),
    };
    CGImageRef image = CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef)options);
    CFRelease(source);
    if (!image) return nil;
    NSImage *result = [[NSImage alloc] initWithCGImage:image size:NSZeroSize];
    CGImageRelease(image);
    return result;
}


// ---------------------------------------------------------------- avatar

@interface FSIAvatar : NSView
@property (nonatomic, copy) NSString *initial;
@property (nonatomic, copy) NSImage *(^picture)(void);
@property (nonatomic, strong) NSColor *tint;
@end

@implementation FSIAvatar
- (BOOL)isFlipped { return NO; }
- (void)drawRect:(NSRect)dirty {
    NSBezierPath *circle = [NSBezierPath bezierPathWithOvalInRect:self.bounds];
    NSImage *image = self.picture ? self.picture() : nil;
    if (image) {
        [NSGraphicsContext saveGraphicsState];
        [circle addClip];
        [image drawInRect:self.bounds fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
        [NSGraphicsContext restoreGraphicsState];
        return;
    }
    [(self.tint ?: NSColor.systemGrayColor) setFill];
    [circle fill];
    CGFloat size = MAX(10, self.bounds.size.height * 0.42);
    NSDictionary *attrs = @{NSFontAttributeName: [NSFont systemFontOfSize:size weight:NSFontWeightSemibold],
                            NSForegroundColorAttributeName: NSColor.whiteColor};
    NSSize text = [self.initial sizeWithAttributes:attrs];
    [self.initial drawAtPoint:NSMakePoint(NSMidX(self.bounds) - text.width / 2, NSMidY(self.bounds) - text.height / 2)
               withAttributes:attrs];
}
- (BOOL)isAccessibilityElement { return NO; }
@end

// ---------------------------------------------------------------- row

// A clickable area with a hover wash, for the media row, a member and a
// group. Its labels and pictures are subviews that let the pointer through.
@interface FSIRow : NSView
@property (nonatomic, copy) NSString *rid;
@property (nonatomic, copy) void (^click)(NSString *);
@property (nonatomic, assign) CGFloat bleed;
@property (nonatomic, assign) BOOL hover, pressed;
@end

@implementation FSIRow
- (BOOL)isFlipped { return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (NSView *)hitTest:(NSPoint)p { return NSPointInRect([self convertPoint:p fromView:self.superview], self.bounds) ? self : nil; }
- (void)updateTrackingAreas {
    for (NSTrackingArea *a in self.trackingAreas) [self removeTrackingArea:a];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:self.bounds
        options:NSTrackingMouseEnteredAndExited | NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect owner:self userInfo:nil]];
    [super updateTrackingAreas];
}
- (void)mouseEntered:(NSEvent *)e { self.hover = YES; [self setNeedsDisplay:YES]; }
- (void)mouseExited:(NSEvent *)e { self.hover = NO; self.pressed = NO; [self setNeedsDisplay:YES]; }
- (void)mouseDown:(NSEvent *)e { self.pressed = YES; [self setNeedsDisplay:YES]; }
- (void)mouseUp:(NSEvent *)e {
    BOOL inside = NSPointInRect([self convertPoint:e.locationInWindow fromView:nil], self.bounds);
    BOOL fire = self.pressed && inside;
    self.pressed = NO;
    [self setNeedsDisplay:YES];
    if (fire && self.click) self.click(self.rid);
}
- (void)resetCursorRects { [self addCursorRect:self.bounds cursor:NSCursor.pointingHandCursor]; }
- (void)drawRect:(NSRect)dirty {
    if (!self.hover && !self.pressed) return;
    NSColor *wash = self.pressed ? NSColor.tertiaryLabelColor : NSColor.quaternaryLabelColor;
    [wash setFill];
    [[NSBezierPath bezierPathWithRoundedRect:NSInsetRect(self.bounds, -self.bleed, 0) xRadius:6 yRadius:6] fill];
}
- (BOOL)acceptsFirstResponder { return self.rid.length > 0; }
- (void)keyDown:(NSEvent *)event {
    if (event.keyCode == 36 || event.keyCode == 49) { [self accessibilityPerformPress]; return; }
    [super keyDown:event];
}
- (BOOL)becomeFirstResponder {
    [self scrollRectToVisible:self.bounds];
    return [super becomeFirstResponder];
}
- (BOOL)isAccessibilityElement { return YES; }
- (NSAccessibilityRole)accessibilityRole { return NSAccessibilityButtonRole; }
- (BOOL)accessibilityPerformPress { if (self.click) self.click(self.rid); return YES; }
@end

// The thumbnail of a picture or video.
@interface FSIThumb : FSIRow
@property (nonatomic, copy) NSImage *(^picture)(void);
@property (nonatomic, assign) BOOL video;
@property (nonatomic, copy) NSString *seconds;
@end
@implementation FSIThumb
- (void)drawRect:(NSRect)dirty {
    NSBezierPath *shape = [NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:6 yRadius:6];
    [NSGraphicsContext saveGraphicsState];
    [shape addClip];
    NSImage *image = self.picture ? self.picture() : nil;
    if (image) {
        // Cover the square: the longer side is cropped at both ends.
        NSSize s = image.size;
        CGFloat side = MIN(s.width, s.height);
        NSRect from = NSMakeRect((s.width - side) / 2, (s.height - side) / 2, side, side);
        [image drawInRect:self.bounds fromRect:from operation:NSCompositingOperationSourceOver fraction:1
                respectFlipped:YES hints:nil];
    } else {
        [NSColor.quaternaryLabelColor setFill];
        NSRectFill(self.bounds);
    }
    if (self.video) {
        NSRect disc = NSMakeRect(NSMidX(self.bounds) - 15, NSMidY(self.bounds) - 15, 30, 30);
        [[NSColor colorWithWhite:0 alpha:0.55] setFill];
        [[NSBezierPath bezierPathWithOvalInRect:disc] fill];
        NSImage *play = [NSImage imageWithSystemSymbolName:@"play.fill" accessibilityDescription:nil];
        NSImage *white = [play imageWithSymbolConfiguration:[NSImageSymbolConfiguration configurationWithPaletteColors:@[NSColor.whiteColor]]];
        [white drawInRect:NSMakeRect(disc.origin.x + 9, disc.origin.y + 8, 13, 14)];
        if (self.seconds.length) {
            NSDictionary *a = @{NSFontAttributeName: [NSFont systemFontOfSize:11 weight:NSFontWeightMedium],
                                NSForegroundColorAttributeName: NSColor.whiteColor};
            NSSize t = [self.seconds sizeWithAttributes:a];
            NSRect badge = NSMakeRect(NSMaxX(self.bounds) - t.width - 12, NSMaxY(self.bounds) - t.height - 8, t.width + 8, t.height + 4);
            [[NSColor colorWithWhite:0 alpha:0.55] setFill];
            [[NSBezierPath bezierPathWithRoundedRect:badge xRadius:3 yRadius:3] fill];
            [self.seconds drawAtPoint:NSMakePoint(badge.origin.x + 4, badge.origin.y + 2) withAttributes:a];
        }
    }
    [NSGraphicsContext restoreGraphicsState];
    if (self.hover) {
        [[NSColor colorWithWhite:1 alpha:0.1] setFill];
        [shape fill];
    }
}
@end

// ---------------------------------------------------------------- column

@interface FSIDocument : NSView
@end
@implementation FSIDocument
- (BOOL)isFlipped { return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
@end

@interface FSIColumn : NSObject <NSTextViewDelegate, NSSearchFieldDelegate>
@property (nonatomic, strong) FSIDocument *pane;
@property (nonatomic, strong) NSView *header;
@property (nonatomic, copy) NSDictionary *headerSpec;
@property (nonatomic, strong) NSView *fields;
@property (nonatomic, strong) NSSearchField *search;
@property (nonatomic, strong) NSScrollView *editor;
@property (nonatomic, strong) NSScrollView *scroll;
@property (nonatomic, strong) FSIDocument *doc;
@property (nonatomic, assign) FSINotify notify;
@property (nonatomic, copy) NSData *last;
@property (nonatomic, copy) NSString *key;
@property (nonatomic, copy) NSString *owner;
@property (nonatomic, assign) CGFloat laidWidth;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSData *> *blobs;
@property (nonatomic, strong) NSCache<NSString *, NSImage *> *pictures;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSNumber *> *toggles;
@end

static FSIColumn *column;

static NSString *str(id v) { return [v isKindOfClass:NSString.class] ? v : @""; }

@implementation FSIColumn

- (void)send:(NSString *)rid {
    if (!self.notify) return;
    NSData *d = [rid dataUsingEncoding:NSUTF8StringEncoding];
    self.notify(d.bytes, d.length);
}

- (NSImage *)pictureAt:(NSString *)path pixels:(NSUInteger)pixels {
    if (!path.length) return nil;
    NSString *key = [NSString stringWithFormat:@"%lu:%@", (unsigned long)pixels, path];
    NSImage *image = [self.pictures objectForKey:key];
    if (!image) {
        image = thumbnail(CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path], NULL), pixels);
        if (image) [self.pictures setObject:image forKey:key];
    }
    return image;
}

- (NSImage *)blobNamed:(NSString *)key {
    NSData *data = self.blobs[key];
    if (!data) return nil;
    NSImage *image = [self.pictures objectForKey:key];
    if (!image) {
        image = thumbnail(CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL), 256);
        if (image) [self.pictures setObject:image forKey:key];
    }
    return image;
}

- (NSTextField *)label:(NSString *)text size:(CGFloat)size weight:(NSFontWeight)weight colour:(NSColor *)colour {
    NSTextField *l = [NSTextField labelWithString:text];
    l.font = [NSFont systemFontOfSize:size weight:weight];
    l.textColor = colour;
    l.lineBreakMode = NSLineBreakByTruncatingTail;
    return l;
}

- (NSButton *)softButton:(NSDictionary *)b {
    NSButton *button = [NSButton buttonWithTitle:str(b[@"title"]) target:self action:@selector(buttonPressed:)];
    NSString *symbol = str(b[@"symbol"]);
    if (symbol.length) {
        button.image = [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:nil];
        button.imagePosition = NSImageLeading;
        button.imageHugsTitle = YES;
    }
    button.bezelStyle = NSBezelStyleRounded;
    button.controlSize = NSControlSizeLarge;
    button.identifier = str(b[@"id"]);
    if ([b[@"selected"] boolValue]) {
        button.bezelColor = NSColor.controlAccentColor;
        button.accessibilityValue = @YES;
    }
    button.enabled = b[@"enabled"] ? [b[@"enabled"] boolValue] : YES;
    button.accessibilityLabel = str(b[@"title"]);
    [button sizeToFit];
    return button;
}

- (void)buttonPressed:(NSButton *)b { [self send:b.identifier]; }

- (FSIRow *)rowAt:(CGFloat)y width:(CGFloat)w height:(CGFloat)h id:(NSString *)rid label:(NSString *)label {
    FSIRow *row = [[FSIRow alloc] initWithFrame:NSMakeRect(kMargin, y, w - 2 * kMargin, h)];
    row.rid = rid;
    row.identifier = rid;
    row.bleed = 6;
    __weak FSIColumn *weak = self;
    row.click = ^(NSString *r) { [weak send:r]; };
    row.accessibilityLabel = label;
    return row;
}

- (void)controlTextDidChange:(NSNotification *)notification {
    NSSearchField *field = notification.object;
    NSTextView *editor = (NSTextView *)field.currentEditor;
    if (field == self.search && !editor.hasMarkedText)
        [self send:[field.identifier stringByAppendingString:editor.string ?: field.stringValue]];
}

- (void)textDidChange:(NSNotification *)notification {
    NSTextView *view = notification.object;
    if (view == self.editor.documentView && !view.hasMarkedText)
        [self send:[view.identifier stringByAppendingString:view.string]];
}

// Links carry only page-local action identifiers. Let the app decide
// whether a target may be opened, even after a chat switch.
- (BOOL)textView:(NSTextView *)view clickedOnLink:(id)link atIndex:(NSUInteger)index {
    [self send:str(link)];
    return YES;
}

// Lays the page out for `width`. Returns the height.
- (CGFloat)layout:(NSDictionary *)model width:(CGFloat)w {
    // Keep the actual editor and field editor mounted while results arrive,
    // including during marked-text input and while resizing the pane.
    NSDictionary *first = [model[@"items"] firstObject];
    NSString *control = str(first[@"id"]);
    if (![self.fields.identifier isEqual:control]) self.fields = nil;
    if (![self.search.identifier isEqual:control]) self.search = nil;
    if (![self.editor.identifier isEqual:control]) self.editor = nil;
    for (NSView *v in [self.doc.subviews copy]) {
        if (v != self.search && v != self.editor && v != self.fields) [v removeFromSuperview];
    }
    __weak FSIColumn *provider = self;
    CGFloat y = 12;
    CGFloat inner = MAX(1, w - 2 * kMargin);
    CGFloat gap = 8;
    for (NSDictionary *item in model[@"items"]) {
        NSString *t = str(item[@"t"]);
        CGFloat extra = [item[@"space"] doubleValue];
        y += extra;
        if ([t isEqual:@"fields"]) {
            BOOL fresh = !self.fields;
            if (fresh) {
                self.fields = controlView(item, inner, self.notify);
                [self.doc addSubview:self.fields];
            }
            self.fields.frame = NSMakeRect(kMargin, y, inner, NSHeight(self.fields.frame));
            if (fresh) [self.fields.window makeFirstResponder:self.fields.subviews.firstObject];
            y += NSHeight(self.fields.frame) + gap;
        } else if ([t isEqual:@"permission"]) {
            NSView *toggle = controlView(item, inner, self.notify);
            [toggle setFrameOrigin:NSMakePoint(kMargin, y)];
            [self.doc addSubview:toggle];
            y += NSHeight(toggle.frame) + gap;
        } else if ([t isEqual:@"search"]) {
            if (!self.search) {
                self.search = [[NSSearchField alloc] initWithFrame:NSZeroRect];
                self.search.identifier = control;
                self.search.stringValue = str(item[@"text"]);
                self.search.placeholderString = str(item[@"hint"]);
                self.search.accessibilityLabel = str(item[@"hint"]);
                self.search.delegate = self;
                [self.doc addSubview:self.search];
            }
            self.search.frame = NSMakeRect(kMargin, y, inner, 28);
            y += 28 + gap;
        } else if ([t isEqual:@"editor"]) {
            NSTextField *title = [self label:str(item[@"title"]) size:14 weight:NSFontWeightSemibold colour:NSColor.labelColor];
            title.frame = NSMakeRect(kMargin, y, inner, 20);
            [self.doc addSubview:title];
            y += 20 + gap;
            BOOL fresh = !self.editor;
            if (fresh) {
                self.editor = [NSTextView scrollableTextView];
                self.editor.identifier = control;
                self.editor.borderType = NSBezelBorder;
                self.editor.autohidesScrollers = YES;
                [self.doc addSubview:self.editor];
            }
            self.editor.frame = NSMakeRect(kMargin, y, inner, 100);
            NSTextView *editor = (NSTextView *)self.editor.documentView;
            if (fresh) {
                editor.identifier = control;
                editor.richText = NO;
                editor.importsGraphics = NO;
                editor.font = [NSFont systemFontOfSize:14];
                editor.textContainerInset = NSMakeSize(5, 6);
                editor.string = str(item[@"text"]);
                editor.accessibilityLabel = str(item[@"hint"]);
                editor.delegate = self;
            }
            editor.editable = [item[@"enabled"] boolValue];
            if (fresh && editor.isEditable) [editor.window makeFirstResponder:editor];
            y += 100 + gap;
        } else if ([t isEqual:@"annotation"] || [t isEqual:@"source"]) {
            BOOL source = [t isEqual:@"source"];
            if (source) {
                NSTextField *sender = [self label:str(item[@"sender"]) size:12 weight:NSFontWeightRegular colour:NSColor.secondaryLabelColor];
                sender.frame = NSMakeRect(kMargin, y, inner, 17);
                [self.doc addSubview:sender];
                y += 19;
            }
            NSTextField *l = [NSTextField wrappingLabelWithString:str(item[@"text"])];
            l.font = [NSFont systemFontOfSize:source ? 13 : 14 weight:source ? NSFontWeightRegular : NSFontWeightSemibold];
            l.selectable = YES;
            l.preferredMaxLayoutWidth = inner;
            CGFloat height = ceil([l sizeThatFits:NSMakeSize(inner, CGFLOAT_MAX)].height);
            l.frame = NSMakeRect(kMargin, y, inner, height);
            [self.doc addSubview:l];
            y += height + gap;
        } else if ([t isEqual:@"loading"]) {
            NSProgressIndicator *spinner = [[NSProgressIndicator alloc] initWithFrame:NSMakeRect((w - 20) / 2, y, 20, 20)];
            spinner.style = NSProgressIndicatorStyleSpinning;
            [self.doc addSubview:spinner];
            [spinner startAnimation:nil];
            y += 20 + gap;
        } else if ([t isEqual:@"photo"]) {
            CGFloat size = MIN(200, MAX(120, inner * 0.55));
            FSIAvatar *avatar = [[FSIAvatar alloc] initWithFrame:NSMakeRect((w - size) / 2, y, size, size)];
            NSString *name = str(item[@"name"]);
            avatar.initial = name.length ? [[name substringToIndex:[name rangeOfComposedCharacterSequenceAtIndex:0].length] uppercaseString] : @"";
            avatar.tint = [NSColor colorWithHue:(str(item[@"seed"]).hash % 360) / 360.0 saturation:0.55 brightness:0.72 alpha:1];
            NSString *path = str(item[@"path"]);
            avatar.picture = ^{ return [provider pictureAt:path pixels:400]; };
            [self.doc addSubview:avatar];
            NSString *action = str(item[@"id"]);
            if (action.length) {
                // The picture opens the viewer.
                FSIRow *hit = [[FSIRow alloc] initWithFrame:avatar.frame];
                hit.rid = action;
                __weak FSIColumn *weak = self;
                hit.click = ^(NSString *r) { [weak send:r]; };
                hit.accessibilityLabel = str(item[@"label"]);
                hit.toolTip = str(item[@"label"]);
                [self.doc addSubview:hit];
            }
            y += size + 6 + gap;
        } else if ([t isEqual:@"title"]) {
            NSTextField *l = [NSTextField wrappingLabelWithString:str(item[@"text"])];
            l.font = [NSFont systemFontOfSize:19 weight:NSFontWeightBold];
            l.alignment = NSTextAlignmentCenter;
            l.selectable = YES;
            l.preferredMaxLayoutWidth = inner;
            NSSize fit = [l sizeThatFits:NSMakeSize(inner, CGFLOAT_MAX)];
            l.frame = NSMakeRect(kMargin, y, inner, ceil(fit.height));
            [self.doc addSubview:l];
            y += ceil(fit.height) + gap;
        } else if ([t isEqual:@"line"]) {
            NSString *tone = str(item[@"tone"]);
            NSColor *colour = [tone isEqual:@"dim"] ? NSColor.tertiaryLabelColor : NSColor.secondaryLabelColor;
            NSTextField *l = [NSTextField wrappingLabelWithString:str(item[@"text"])];
            l.font = [NSFont systemFontOfSize:[item[@"size"] doubleValue] ?: 13.5];
            l.textColor = colour;
            l.alignment = NSTextAlignmentCenter;
            l.selectable = [item[@"selectable"] boolValue];
            NSSize fit = [l sizeThatFits:NSMakeSize(inner, CGFLOAT_MAX)];
            l.frame = NSMakeRect(kMargin, y, inner, ceil(fit.height));
            [self.doc addSubview:l];
            y += ceil(fit.height) + gap;
        } else if ([t isEqual:@"timer"]) {
            BOOL enabled = [item[@"enabled"] boolValue];
            NSTextField *l = [self label:str(item[@"text"]) size:12.5 weight:NSFontWeightRegular colour:NSColor.secondaryLabelColor];
            [l sizeToFit];
            CGFloat tw = MIN(l.frame.size.width, inner - 17);
            CGFloat total = 12 + 5 + tw;
            FSIRow *row = [self rowAt:y width:w height:20 id:@"" label:str(item[@"text"])];
            row.bleed = 8;
            NSImageView *icon = [NSImageView imageViewWithImage:[NSImage imageWithSystemSymbolName:@"timer" accessibilityDescription:nil]];
            icon.contentTintColor = NSColor.secondaryLabelColor;
            icon.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:11 weight:NSFontWeightRegular];
            CGFloat x0 = (row.frame.size.width - total) / 2;
            icon.frame = NSMakeRect(x0, 3, 13, 14);
            l.frame = NSMakeRect(x0 + 17, 1, tw, 18);
            [row addSubview:icon];
            [row addSubview:l];
            if (enabled) {
                NSArray *choices = item[@"choices"];
                __weak FSIColumn *weak = self;
                __weak FSIRow *weakRow = row;
                row.click = ^(NSString * __unused r) {
                    NSMenu *menu = [NSMenu new];
                    for (NSDictionary *c in choices) {
                        NSMenuItem *mi = [menu addItemWithTitle:str(c[@"title"]) action:@selector(menuChosen:) keyEquivalent:@""];
                        mi.target = weak;
                        mi.representedObject = str(c[@"id"]);
                        mi.state = [c[@"checked"] boolValue] ? NSControlStateValueOn : NSControlStateValueOff;
                    }
                    [menu popUpMenuPositioningItem:nil atLocation:NSMakePoint(0, weakRow.bounds.size.height + 2) inView:weakRow];
                };
            } else {
                row.click = nil;
            }
            [self.doc addSubview:row];
            y += 20 + gap;
            NSString *saving = str(item[@"saving"]);
            if (saving.length) {
                NSTextField *s = [self label:saving size:12.5 weight:NSFontWeightRegular colour:NSColor.tertiaryLabelColor];
                s.alignment = NSTextAlignmentCenter;
                s.frame = NSMakeRect(kMargin, y, inner, 16);
                [self.doc addSubview:s];
                y += 16 + gap;
            }
        } else if ([t isEqual:@"actions"]) {
            // As many buttons per row as fit, each row centred.
            NSMutableArray<NSButton *> *buttons = [NSMutableArray new];
            for (NSDictionary *b in item[@"buttons"]) [buttons addObject:[self softButton:b]];
            NSUInteger start = 0;
            while (start < buttons.count) {
                NSUInteger end = start;
                CGFloat total = 0, h = 0;
                while (end < buttons.count) {
                    CGFloat bw = buttons[end].frame.size.width;
                    CGFloat grown = end == start ? bw : total + 8 + bw;
                    if (end > start && grown > inner) break;
                    total = grown;
                    h = MAX(h, buttons[end].frame.size.height);
                    end++;
                }
                CGFloat x = (w - total) / 2;
                for (NSUInteger i = start; i < end; i++) {
                    NSButton *b = buttons[i];
                    b.frame = NSMakeRect(x, y, b.frame.size.width, h);
                    x += b.frame.size.width + 8;
                    [self.doc addSubview:b];
                }
                y += h + gap;
                start = end;
            }
        } else if ([t isEqual:@"button"]) {
            NSButton *b = [self softButton:item];
            if ([item[@"danger"] boolValue]) {
                b.bezelColor = NSColor.systemRedColor;
                b.contentTintColor = NSColor.whiteColor;
                b.attributedTitle = [[NSAttributedString alloc] initWithString:b.title attributes:@{
                    NSForegroundColorAttributeName: NSColor.whiteColor,
                    NSFontAttributeName: [NSFont systemFontOfSize:13 weight:NSFontWeightSemibold]}];
                [b sizeToFit];
            }
            b.frame = NSMakeRect((w - b.frame.size.width) / 2, y, b.frame.size.width, b.frame.size.height);
            [self.doc addSubview:b];
            y += b.frame.size.height + gap;
        } else if ([t isEqual:@"heading"]) {
            NSTextField *l = [self label:str(item[@"text"]) size:12.5 weight:NSFontWeightMedium colour:NSColor.secondaryLabelColor];
            l.frame = NSMakeRect(kMargin, y, inner, 16);
            [self.doc addSubview:l];
            y += 16 + 4;
        } else if ([t isEqual:@"description"]) {
            NSTextView *l = [[NSTextView alloc] initWithFrame:NSMakeRect(kMargin, y, inner, 1)];
            l.drawsBackground = NO;
            l.editable = NO;
            l.selectable = YES;
            l.delegate = self;
            l.textContainerInset = NSZeroSize;
            l.textContainer.lineFragmentPadding = 0;
            l.textContainer.containerSize = NSMakeSize(inner, CGFLOAT_MAX);
            for (NSDictionary *run in item[@"runs"]) {
                NSFontWeight weight = [run[@"bold"] boolValue] ? NSFontWeightSemibold : NSFontWeightRegular;
                NSFont *font = [run[@"mono"] boolValue] ? [NSFont monospacedSystemFontOfSize:13.5 weight:weight] :
                    [NSFont systemFontOfSize:13.5 weight:weight];
                if ([run[@"italic"] boolValue]) font = [NSFontManager.sharedFontManager convertFont:font toHaveTrait:NSItalicFontMask];
                NSMutableDictionary *attrs = [@{NSFontAttributeName:font, NSForegroundColorAttributeName:NSColor.labelColor} mutableCopy];
                if ([run[@"strike"] boolValue]) attrs[NSStrikethroughStyleAttributeName] = @(NSUnderlineStyleSingle);
                if (str(run[@"link"]).length) attrs[NSLinkAttributeName] = str(run[@"link"]);
                [l.textStorage appendAttributedString:[[NSAttributedString alloc] initWithString:str(run[@"text"]) attributes:attrs]];
            }
            NSLayoutManager *manager = l.layoutManager;
            [manager ensureLayoutForTextContainer:l.textContainer];
            CGFloat height = ceil([manager usedRectForTextContainer:l.textContainer].size.height);
            CGFloat maxHeight = [manager defaultLineHeightForFont:[NSFont systemFontOfSize:13.5]] * [item[@"lines"] integerValue];
            BOOL clamped = ![item[@"expanded"] boolValue] && height > maxHeight + 1;
            if (clamped) {
                l.textContainer.maximumNumberOfLines = [item[@"lines"] integerValue];
                l.textContainer.lineBreakMode = NSLineBreakByTruncatingTail;
                height = ceil(maxHeight);
            }
            l.verticallyResizable = NO;
            l.frame = NSMakeRect(kMargin, y, inner, height);
            [self.doc addSubview:l];
            y += height + 4;
            if (clamped) {
                NSButton *more = [NSButton buttonWithTitle:str(item[@"more"]) target:self action:@selector(buttonPressed:)];
                more.bordered = NO;
                more.contentTintColor = NSColor.linkColor;
                more.font = [NSFont systemFontOfSize:13];
                more.identifier = str(item[@"id"]);
                [more sizeToFit];
                more.frame = NSMakeRect(kMargin, y, more.frame.size.width, 20);
                [self.doc addSubview:more];
                y += 20 + 4;
            }
        } else if ([t isEqual:@"media"] || [t isEqual:@"grid"]) {
            if ([t isEqual:@"media"]) {
                FSIRow *row = [self rowAt:y width:w height:36 id:str(item[@"id"]) label:str(item[@"title"])];
                NSTextField *title = [self label:str(item[@"title"]) size:13.5 weight:NSFontWeightRegular colour:NSColor.secondaryLabelColor];
                title.frame = NSMakeRect(0, 9, row.frame.size.width - 60, 18);
                NSImageView *chevron = [NSImageView imageViewWithImage:[NSImage imageWithSystemSymbolName:@"chevron.right" accessibilityDescription:nil]];
                chevron.contentTintColor = NSColor.tertiaryLabelColor;
                chevron.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:12 weight:NSFontWeightSemibold];
                chevron.frame = NSMakeRect(row.frame.size.width - 16, 9, 16, 18);
                [row addSubview:title];
                [row addSubview:chevron];
                NSString *detail = str(item[@"detail"]);
                if (detail.length) {
                    NSTextField *count = [self label:detail size:13 weight:NSFontWeightRegular colour:NSColor.tertiaryLabelColor];
                    count.alignment = NSTextAlignmentRight;
                    count.frame = NSMakeRect(row.frame.size.width - 16 - 52, 9, 50, 18);
                    [row addSubview:count];
                }
                [self.doc addSubview:row];
                y += 36 + gap;
            }
            NSArray *thumbs = item[@"thumbs"];
            if (thumbs.count) {
                CGFloat cell = MIN((inner - 2 * 4) / 3.0, 110);
                CGFloat x = kMargin;
                for (NSDictionary *th in thumbs) {
                    FSIThumb *thumb = [[FSIThumb alloc] initWithFrame:NSMakeRect(x, y, cell, cell)];
                    thumb.rid = str(th[@"id"]);
                    __weak FSIColumn *weak = self;
                    thumb.click = ^(NSString *r) { [weak send:r]; };
                    // Resolve only thumbnails that enter the viewport. Views
                    // never pin a decoded image after the cache evicts it.
                    NSString *path = str(th[@"path"]), *key = str(th[@"key"]);
                    thumb.picture = ^{ return path.length ? [provider pictureAt:path pixels:256] : [provider blobNamed:key]; };
                    thumb.video = [th[@"video"] boolValue];
                    thumb.seconds = str(th[@"seconds"]);
                    thumb.accessibilityLabel = str(th[@"label"]);
                    [self.doc addSubview:thumb];
                    x += cell + 4;
                }
                y += cell + gap;
            }
        } else if ([t isEqual:@"rows"]) {
            for (NSDictionary *r in item[@"rows"]) {
                FSIRow *row = [self rowAt:y width:w height:30 id:str(r[@"id"]) label:str(r[@"name"])];
                row.bleed = 0;
                FSIAvatar *avatar = [[FSIAvatar alloc] initWithFrame:NSMakeRect(4, 3, 24, 24)];
                NSString *name = str(r[@"name"]);
                NSString *trimmed = [name hasPrefix:@"~"] ? [name substringFromIndex:1] : name;
                avatar.initial = trimmed.length ? [[trimmed substringToIndex:[trimmed rangeOfComposedCharacterSequenceAtIndex:0].length] uppercaseString] : @"";
                avatar.tint = [NSColor colorWithHue:(str(r[@"seed"]).hash % 360) / 360.0 saturation:0.55 brightness:0.72 alpha:1];
                NSString *path = str(r[@"avatar"]);
                avatar.picture = ^{ return [provider pictureAt:path pixels:64]; };
                [row addSubview:avatar];
                CGFloat end = row.frame.size.width - 4;
                NSView *menu = nil;
                if ([r[@"choices"] count]) {
                    end -= 30;
                    menu = controlView(@{@"t":@"menu", @"choices":r[@"choices"], @"label":name}, 30, self.notify);
                    [menu setFrameOrigin:NSMakePoint(kMargin + end, y)];
                }
                NSString *tag = str(r[@"tag"]);
                if (tag.length) {
                    NSTextField *pill = [self label:tag size:11.5 weight:NSFontWeightRegular colour:NSColor.controlAccentColor];
                    [pill sizeToFit];
                    CGFloat pw = pill.frame.size.width + 12;
                    NSView *back = [[NSView alloc] initWithFrame:NSMakeRect(end - pw, 4, pw, 22)];
                    back.wantsLayer = YES;
                    back.layer.cornerRadius = 6;
                    back.layer.backgroundColor = [NSColor.controlAccentColor colorWithAlphaComponent:0.14].CGColor;
                    pill.frame = NSMakeRect(6, 3, pill.frame.size.width, 16);
                    [back addSubview:pill];
                    [row addSubview:back];
                    end -= pw + 6;
                }
                NSTextField *label = [self label:name size:13 weight:NSFontWeightRegular colour:NSColor.labelColor];
                label.frame = NSMakeRect(34, 6, MAX(20, end - 34), 18);
                [row addSubview:label];
                [self.doc addSubview:row];
                if (menu) [self.doc addSubview:menu];
                y += 30;
            }
            y += gap - 4;
        } else if ([t isEqual:@"nav"]) {
            FSIRow *row = [self rowAt:y width:w height:40 id:str(item[@"id"]) label:str(item[@"title"])];
            NSView *tile = [[NSView alloc] initWithFrame:NSMakeRect(0, 4, 32, 32)];
            tile.wantsLayer = YES;
            tile.layer.cornerRadius = 16;
            tile.layer.backgroundColor = [NSColor.controlAccentColor colorWithAlphaComponent:0.16].CGColor;
            NSImageView *glyph = [NSImageView imageViewWithImage:[NSImage imageWithSystemSymbolName:str(item[@"symbol"]) accessibilityDescription:nil]];
            glyph.contentTintColor = NSColor.controlAccentColor;
            glyph.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:14 weight:NSFontWeightRegular];
            glyph.frame = NSMakeRect(6, 6, 20, 20);
            [tile addSubview:glyph];
            NSTextField *label = [self label:str(item[@"title"]) size:13.5 weight:NSFontWeightMedium colour:NSColor.labelColor];
            NSString *detail = str(item[@"detail"]);
            label.frame = NSMakeRect(42, detail.length ? 2 : 11, row.frame.size.width - 70, 18);
            if (detail.length) {
                NSTextField *secondary = [self label:detail size:12 weight:NSFontWeightRegular colour:NSColor.secondaryLabelColor];
                secondary.frame = NSMakeRect(42, 21, row.frame.size.width - 70, 16);
                [row addSubview:secondary];
                row.accessibilityHelp = detail;
            }
            NSImageView *chevron = [NSImageView imageViewWithImage:[NSImage imageWithSystemSymbolName:@"chevron.right" accessibilityDescription:nil]];
            chevron.contentTintColor = NSColor.tertiaryLabelColor;
            chevron.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:12 weight:NSFontWeightSemibold];
            chevron.frame = NSMakeRect(row.frame.size.width - 16, 11, 16, 18);
            [row addSubview:tile];
            [row addSubview:label];
            [row addSubview:chevron];
            [self.doc addSubview:row];
            y += 40 + gap;
        }
    }
    return y + 12;
}

- (void)menuChosen:(NSMenuItem *)item { [self send:item.representedObject]; }

@end

static FSIColumn *ensureColumn(void) {
    if (column) return column;
    column = [FSIColumn new];
    column.pictures = [NSCache new];
    column.pictures.countLimit = 48;
    column.blobs = [NSMutableDictionary new];
    column.doc = [[FSIDocument alloc] initWithFrame:NSZeroRect];
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSZeroRect];
    scroll.drawsBackground = NO;
    scroll.hasVerticalScroller = YES;
    scroll.autohidesScrollers = YES;
    scroll.scrollerStyle = NSScrollerStyleOverlay;
    scroll.borderType = NSNoBorder;
    scroll.documentView = column.doc;
    scroll.hidden = YES;
    scroll.accessibilityLabel = @"Info";
    column.pane = [[FSIDocument alloc] initWithFrame:NSZeroRect];
    column.pane.wantsLayer = YES;
    [column.pane addSubview:scroll];
    column.scroll = scroll;
    return column;
}

// Describes the column: shows, moves, rebuilds or hides it. `json` is the page,
// Geometry is in global logical points. The canvas already offsets the inspector.
bool fs_info_column(void *hostPtr, const uint8_t *json, size_t len, const double *rect, const double *clip,
                    double ppp, bool hidden, FSINotify notify) {
    NSView *host = (__bridge NSView *)hostPtr;
    ensureColumn();
    column.notify = notify;
    NSScrollView *scroll = column.scroll;
    if (hidden || !json) {
        column.pane.hidden = YES;
        return column.pane.superview != nil;
    }
    if (!host.window) return false;
    if (column.pane.superview != host) [host addSubview:column.pane positioned:NSWindowAbove relativeTo:nil];
    CGFloat scale = ppp / host.window.backingScaleFactor;
    double r[4], c[4];
    for (int i = 0; i < 4; i++) { r[i] = rect[i] * scale; c[i] = clip[i] * scale; }
    CGFloat x0 = MAX(r[0], c[0]), y0 = MAX(r[1], c[1]);
    CGFloat x1 = MIN(r[0] + r[2], c[0] + c[2]), y1 = MIN(r[1] + r[3], c[1] + c[3]);
    if (x1 <= x0 || y1 <= y0) { column.pane.hidden = YES; return true; }
    NSRect visible = NSMakeRect(x0, y0, x1 - x0, y1 - y0);
    if (!host.isFlipped) visible.origin.y = NSHeight(host.bounds) - NSMaxY(visible);
    if (!NSEqualRects(column.pane.frame, visible)) column.pane.frame = visible;
    column.pane.hidden = NO;
    // The canvas uses physical AppKit points, its controls use the same
    // application zoom as the transcript and the search inspector.
    NSRect logical = NSMakeRect(0, 0, visible.size.width / scale, visible.size.height / scale);
    if (!NSEqualRects(column.pane.bounds, logical)) column.pane.bounds = logical;
    visible = NSMakeRect(0, 60, logical.size.width, MAX(0, logical.size.height - 60));
    if (!NSEqualRects(scroll.frame, visible)) scroll.frame = visible;
    scroll.hidden = NO;
    NSData *data = [NSData dataWithBytes:json length:len];
    CGFloat width = visible.size.width;
    if ([column.last isEqualToData:data] && fabs(column.laidWidth - width) < 0.01) return true;
    NSDictionary *model = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if (![model isKindOfClass:NSDictionary.class]) return true;
    NSArray *panel = model[@"panel"];
    if (panel.count == 4) {
        column.pane.layer.backgroundColor = [NSColor colorWithSRGBRed:[panel[0] doubleValue]/255
            green:[panel[1] doubleValue]/255 blue:[panel[2] doubleValue]/255 alpha:[panel[3] doubleValue]/255].CGColor;
    }
    NSString *key = str(model[@"key"]);
    NSString *title = str(model[@"title"]);
    scroll.accessibilityLabel = title.length ? title : @"Info";
    NSPoint at = scroll.contentView.bounds.origin;
    column.last = data;
    column.laidWidth = width;
    BOOL changedOwner = ![model[@"owner"] isEqual:column.owner];
    if (changedOwner) {
        column.fields = nil;
        column.search = nil;
        column.editor = nil;
    }
    column.owner = str(model[@"owner"]);
    if (changedOwner || ![column.headerSpec isEqual:model[@"header"]] || fabs(NSWidth(column.header.frame) + 2 * kMargin - width) > 0.01) {
        [column.header removeFromSuperview];
        column.headerSpec = model[@"header"];
        column.header = controlView(column.headerSpec, MAX(1, width - 2 * kMargin), notify);
        [column.header setFrameOrigin:NSMakePoint(kMargin, 0)];
        [column.pane addSubview:column.header];
    }
    CGFloat height = [column layout:model width:width];
    column.doc.frame = NSMakeRect(0, 0, width, MAX(height, visible.size.height));
    if (![column.key isEqual:key]) {
        column.key = key;
        [scroll.contentView scrollToPoint:NSZeroPoint];
    } else {
        CGFloat maxY = MAX(0, height - visible.size.height);
        [scroll.contentView scrollToPoint:NSMakePoint(0, MIN(at.y, maxY))];
    }
    [scroll reflectScrolledClipView:scroll.contentView];
    NSString *focus = str(model[@"focus"]);
    if ([focus isEqual:@"back"]) [host.window makeFirstResponder:column.header.subviews.firstObject];
    else if (focus.length) {
        for (NSView *v in column.doc.subviews) {
            if ([v.identifier isEqual:focus]) { [host.window makeFirstResponder:v]; break; }
        }
    }
    return true;
}

// Gives the column a picture's bytes under `key` (a message thumbnail). The
// column keeps only the keys the page that follows names.
void fs_info_column_image(const char *key, const uint8_t *bytes, size_t len) {
    ensureColumn();
    column.blobs[[NSString stringWithUTF8String:key]] = [NSData dataWithBytes:bytes length:len];
    [column.pictures removeObjectForKey:[NSString stringWithUTF8String:key]];
    column.last = nil;
}

void fs_info_column_drop_image(const char *key) {
    NSString *name = [NSString stringWithUTF8String:key];
    [column.blobs removeObjectForKey:name];
    [column.pictures removeObjectForKey:name];
    column.last = nil;
}

void fs_info_column_forget(void) {
    if (!column) return;
    [column.blobs removeAllObjects];
    [column.pictures removeAllObjects];
}

void fs_info_column_remove(void) {
    if (!column) return;
    [column.pane removeFromSuperview];
    // Never retain the previous chat's note editor, draft or snapshots.
    column = nil;
}

// Presses the control whose id is `want`, as a click would.
static BOOL pressById(NSView *v, NSString *want) {
    if ([v isKindOfClass:FSIRow.class] && [((FSIRow *)v).rid isEqual:want] && ((FSIRow *)v).click) {
        ((FSIRow *)v).click(want);
        return YES;
    }
    if ([v isKindOfClass:NSButton.class] && [((NSButton *)v).identifier isEqual:want]) {
        [(NSButton *)v performClick:nil];
        return YES;
    }
    for (NSView *sub in v.subviews) if (pressById(sub, want)) return YES;
    return NO;
}

// For the demo's checks: 1 reports the layout, 2 presses the id `arg` names in
// the page's items (buttons, rows, thumbnails), 3 scrolls to the end.
bool fs_info_column_probe(int step, const char *target, char *out, size_t cap) {
    if (!column || !column.pane.superview) { snprintf(out, cap, "no column"); return false; }
    NSScrollView *s = column.scroll;
    switch (step) {
    case 2: {
        NSString *want = [NSString stringWithUTF8String:target];
        BOOL found = pressById(column.pane, want);
        snprintf(out, cap, "press %s found=%d", target, found);
        return found;
    }
    case 3: {
        CGFloat maxY = MAX(0, column.doc.frame.size.height - s.frame.size.height);
        [s.contentView scrollToPoint:NSMakePoint(0, maxY)];
        [s reflectScrolledClipView:s.contentView];
        snprintf(out, cap, "scrolled to %.0f", maxY);
        return true;
    }
    default:
        snprintf(out, cap, "column %.0fx%.0f doc %.0fx%.0f subviews=%lu hidden=%d scrollerStyle=%ld",
                 s.frame.size.width, s.frame.size.height, column.doc.frame.size.width, column.doc.frame.size.height,
                 (unsigned long)column.doc.subviews.count, s.hidden, (long)s.scrollerStyle);
        return true;
    }
}

bool fs_info_column_snapshot(uint8_t **rgba, int *width, int *height, int *x, int *y, void *hostPtr) {
    if (!column || !column.pane.superview || column.pane.hidden) return false;
    NSView *host = (__bridge NSView *)hostPtr;
    NSView *view = column.pane;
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
    CGFloat scale = host.window.backingScaleFactor;
    NSRect f = view.frame;
    CGFloat top = host.isFlipped ? f.origin.y : NSHeight(host.bounds) - NSMaxY(f);
    *x = (int)llround(f.origin.x * scale);
    *y = (int)llround(top * scale);
    return true;
}

void fs_info_column_free(uint8_t *rgba) { free(rgba); }
