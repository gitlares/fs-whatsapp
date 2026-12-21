// A single bounded image plus vector marks. Undo removes a mark, never a bitmap.
#import <AppKit/AppKit.h>
#import <ImageIO/ImageIO.h>

@interface FSMark : NSObject
@property NSBezierPath *path;
@property NSColor *color;
@property NSString *text;
@property NSPoint start;
@property CGFloat size;
@end
@implementation FSMark
@end

@interface FSCanvas : NSView
@property NSImage *photo;
@property NSMutableArray<FSMark *> *marks;
@property NSSegmentedControl *tools;
@property NSPopUpButton *ink;
@property NSTextField *field;
@property NSButton *undoButton;
@property NSButton *done;
@property FSMark *drawing;
- (void)paint;
@end

@implementation FSCanvas
- (NSRect)imageRect {
    NSSize s = self.photo.size;
    NSRect b = self.bounds;
    CGFloat scale = MIN(b.size.width / s.width, b.size.height / s.height);
    return NSMakeRect((b.size.width - s.width * scale)/2, (b.size.height - s.height * scale)/2,
                      s.width * scale, s.height * scale);
}
- (void)paint {
    [self.photo drawAtPoint:NSZeroPoint fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
    for (FSMark *mark in self.marks) {
        [mark.color setStroke];
        if (mark.text) {
            NSFont *font = [NSFont systemFontOfSize:mark.size weight:NSFontWeightSemibold];
            NSDictionary *attrs = @{NSFontAttributeName:font, NSForegroundColorAttributeName:mark.color};
            NSSize size = [mark.text sizeWithAttributes:attrs];
            NSPoint p = NSMakePoint(MAX(0, MIN(mark.start.x, self.photo.size.width-size.width)),
                                   MAX(0, MIN(mark.start.y - size.height/2, self.photo.size.height-size.height)));
            [mark.text drawAtPoint:p withAttributes:attrs];
        } else {
            [mark.path stroke];
        }
    }
}
- (void)drawRect:(NSRect)dirty {
    if (!self.photo) return;
    (void)dirty;
    NSRect r = self.imageRect;
    [NSGraphicsContext saveGraphicsState];
    NSRectClip(r);
    NSAffineTransform *t = [NSAffineTransform transform];
    [t translateXBy:r.origin.x yBy:r.origin.y];
    [t scaleBy:r.size.width / self.photo.size.width];
    [t concat];
    [self paint];
    [NSGraphicsContext restoreGraphicsState];
}
- (void)refresh {
    self.done.enabled = self.undoButton.enabled = self.marks.count > 0;
    self.needsDisplay = YES;
}
- (void)undoMark:(id)sender {
    (void)sender;
    self.drawing = nil;
    [self.marks removeLastObject];
    [self refresh];
}
- (void)toolChanged:(id)sender {
    (void)sender;
    self.field.hidden = self.tools.selectedSegment != 2;
    if (!self.field.hidden) [self.window makeFirstResponder:self.field];
    else [self.window makeFirstResponder:nil];
}
- (NSPoint)location:(NSEvent *)event {
    return [self convertPoint:event.locationInWindow fromView:nil];
}
- (NSPoint)pixel:(NSEvent *)event {
    NSPoint p = [self location:event];
    NSRect r = self.imageRect;
    CGFloat ratio = self.photo.size.width/r.size.width;
    return NSMakePoint((p.x-r.origin.x)*ratio, (p.y-r.origin.y)*ratio);
}
- (void)mouseDown:(NSEvent *)event {
    if (!self.photo || !NSPointInRect([self location:event], self.imageRect) || self.marks.count >= 256) return;
    FSMark *mark = [FSMark new];
    mark.color = self.ink.selectedItem.representedObject;
    mark.start = [self pixel:event];
    CGFloat scale = self.photo.size.width / self.imageRect.size.width;
    if (self.tools.selectedSegment == 2) {
        NSString *text = self.field.stringValue;
        if (!text.length || text.length > 256) {
            [self.window makeFirstResponder:self.field];
            NSBeep();
            return;
        }
        mark.text = text;
        mark.size = 22 * scale;
        self.field.stringValue = @"";
    } else {
        mark.path = [NSBezierPath bezierPath];
        mark.path.lineWidth = 3.5 * scale;
        mark.path.lineCapStyle = NSLineCapStyleRound;
        mark.path.lineJoinStyle = NSLineJoinStyleRound;
        [mark.path moveToPoint:mark.start];
        [mark.path lineToPoint:mark.start];
        self.drawing = mark;
    }
    [self.marks addObject:mark];
    [self refresh];
}
- (void)mouseDragged:(NSEvent *)event {
    FSMark *mark = self.drawing;
    if (!mark || mark.path.elementCount >= 4096) return;
    if (self.tools.selectedSegment == 1) {
        [mark.path removeAllPoints];
        [mark.path moveToPoint:mark.start];
    }
    [mark.path lineToPoint:[self pixel:event]];
    self.needsDisplay = YES;
}
- (void)mouseUp:(NSEvent *)event {
    (void)event;
    self.drawing = nil;
}
@end

@interface FSMarkupSheet : NSPanel
@property FSCanvas *canvas;
@end
static __weak FSMarkupSheet *activeMarkup;
@implementation FSMarkupSheet
- (void)cancelOperation:(id)sender {
    (void)sender;
    [self.sheetParent endSheet:self returnCode:NSModalResponseCancel];
}
- (void)keep:(id)sender {
    (void)sender;
    [self.sheetParent endSheet:self returnCode:NSModalResponseOK];
}
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if ((event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask) == NSEventModifierFlagCommand) {
        if ([event.charactersIgnoringModifiers isEqualToString:@"w"]) {
            [self cancelOperation:nil];
            return YES;
        }
        if ([event.charactersIgnoringModifiers isEqualToString:@"z"] &&
            ![self.firstResponder isKindOfClass:NSText.class]) {
            [self.canvas undoMark:nil];
            return YES;
        }
    }
    return [super performKeyEquivalent:event];
}
@end

void fs_cancel_markup(void) {
    if (NSThread.isMainThread) [activeMarkup cancelOperation:nil];
}

static NSButton *symbol(NSString *name, NSString *label, id target, SEL action) {
    NSButton *b = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:name
        accessibilityDescription:label] target:target action:action];
    b.toolTip = label;
    return b;
}

static NSBitmapImageRep *flatten(FSCanvas *canvas) {
    NSSize s = canvas.photo.size;
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
        pixelsWide:s.width pixelsHigh:s.height bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES
        isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:4*s.width bitsPerPixel:32];
    NSGraphicsContext *gc = [NSGraphicsContext graphicsContextWithBitmapImageRep:rep];
    if (!gc) return nil;
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = gc;
    NSRectFillUsingOperation(NSMakeRect(0,0,s.width,s.height),NSCompositingOperationClear);
    [canvas paint];
    [NSGraphicsContext restoreGraphicsState];
    return rep;
}

// The callback receives borrowed premultiplied RGBA exactly once after a
// successful presentation. A cancelled sheet yields no pixels.
typedef void (*Finish)(void *, const uint8_t *, size_t, size_t);
bool fs_start_markup(const char *path, const uint8_t *pixels, size_t width, size_t height,
                     bool premultiplied, void *token, Finish finish) {
    @autoreleasepool {
        if (!NSThread.isMainThread || activeMarkup) return false;
        NSWindow *parent = NSApp.keyWindow ?: NSApp.mainWindow;
        if (!parent || parent.attachedSheet || parent.sheetParent) return false;
        NSRect frame = NSMakeRect(0, 0, MIN(980, MAX(420, parent.frame.size.width * 0.96)),
                                  MIN(780, MAX(340, parent.frame.size.height * 0.95)));
        FSMarkupSheet *sheet = [[FSMarkupSheet alloc] initWithContentRect:frame
            styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskResizable
            backing:NSBackingStoreBuffered defer:YES];
        sheet.releasedWhenClosed = NO;
        sheet.contentMinSize = NSMakeSize(420, 340);
        FSCanvas *canvas = [[FSCanvas alloc] initWithFrame:NSMakeRect(12,12,frame.size.width-24,frame.size.height-68)];
        sheet.canvas = canvas;
        canvas.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        canvas.marks = [NSMutableArray array];
        [sheet.contentView addSubview:canvas];
        canvas.tools = [NSSegmentedControl segmentedControlWithImages:@[
            [NSImage imageWithSystemSymbolName:@"pencil.tip" accessibilityDescription:@"Draw"],
            [NSImage imageWithSystemSymbolName:@"line.diagonal" accessibilityDescription:@"Line"],
            [NSImage imageWithSystemSymbolName:@"textformat" accessibilityDescription:@"Text"]]
            trackingMode:NSSegmentSwitchTrackingSelectOne target:canvas action:@selector(toolChanged:)];
        canvas.tools.selectedSegment = 0;
        // A menu of swatches avoids loading the shared system color panel.
        canvas.ink = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
        NSArray *colors = @[NSColor.systemRedColor, NSColor.systemOrangeColor, NSColor.systemYellowColor,
                            NSColor.systemGreenColor, NSColor.systemBlueColor, NSColor.systemPurpleColor,
                            NSColor.whiteColor, NSColor.blackColor];
        NSArray *names = @[@"Red", @"Orange", @"Yellow", @"Green", @"Blue", @"Purple", @"White", @"Black"];
        for (NSUInteger i = 0; i < colors.count; i++) {
            NSColor *color = [colors[i] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
            NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:@"" action:nil keyEquivalent:@""];
            item.representedObject = color;
            item.accessibilityLabel = names[i];
            item.image = [NSImage imageWithSize:NSMakeSize(16,16) flipped:NO drawingHandler:^BOOL(NSRect rect) {
                NSBezierPath *dot = [NSBezierPath bezierPathWithOvalInRect:NSInsetRect(rect,1,1)];
                [color setFill];
                [dot fill];
                [NSColor.separatorColor setStroke];
                [dot stroke];
                return YES;
            }];
            [canvas.ink.menu addItem:item];
        }
        [canvas.ink selectItemAtIndex:0];
        canvas.field = [NSTextField textFieldWithString:@""];
        canvas.field.placeholderString = @"Type, then click the photo";
        canvas.field.hidden = YES;
        canvas.undoButton = symbol(@"arrow.uturn.backward", @"Undo", canvas, @selector(undoMark:));
        canvas.done = symbol(@"checkmark", @"Done", sheet, @selector(keep:));
        canvas.done.bezelColor = [NSColor colorWithSRGBRed:0 green:0.5 blue:0.41 alpha:1];
        NSButton *cancel = symbol(@"xmark", @"Cancel", sheet, @selector(cancelOperation:));
        cancel.keyEquivalent = @"\033";
        NSStackView *bar = [NSStackView stackViewWithViews:@[cancel, canvas.tools, canvas.ink,
                                                           canvas.field, canvas.undoButton, canvas.done]];
        bar.spacing = 8;
        bar.translatesAutoresizingMaskIntoConstraints = NO;
        [sheet.contentView addSubview:bar];
        [NSLayoutConstraint activateConstraints:@[
            [bar.centerXAnchor constraintEqualToAnchor:sheet.contentView.centerXAnchor],
            [bar.topAnchor constraintEqualToAnchor:sheet.contentView.topAnchor constant:12],
            [bar.widthAnchor constraintLessThanOrEqualToAnchor:sheet.contentView.widthAnchor constant:-16],
            [canvas.field.widthAnchor constraintLessThanOrEqualToConstant:220],
            [canvas.ink.widthAnchor constraintEqualToConstant:48],
            [canvas.ink.heightAnchor constraintEqualToConstant:26]
        ]];
        [canvas refresh];
        activeMarkup = sheet;
        [parent beginSheet:sheet completionHandler:^(NSModalResponse response) {
            NSBitmapImageRep *output = response == NSModalResponseOK ? flatten(canvas) : nil;
            canvas.photo = nil;
            activeMarkup = nil;
            [sheet close];
            finish(token, output.bitmapData, output.pixelsWide, output.pixelsHigh);
        }];

        // ImageIO reads from the URL on a worker. A clipboard thumbnail is
        // already bounded and is copied before returning to the caller.
        NSURL *url = path ? [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil] : nil;
        NSData *raw = pixels ? [NSData dataWithBytes:pixels length:width*height*4] : nil;
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0), ^{
            @autoreleasepool {
                CGImageRef image = NULL;
                if (url) {
                    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
                    if (source) {
                        NSDictionary *opts = @{
                            (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways:@YES,
                            (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform:@YES,
                            (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize:@1600,
                            (__bridge NSString *)kCGImageSourceShouldCacheImmediately:@YES
                        };
                        image = CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef)opts);
                        CFRelease(source);
                    }
                } else {
                    CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)raw);
                    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
                    CGBitmapInfo alpha = (CGBitmapInfo)(premultiplied ? kCGImageAlphaPremultipliedLast : kCGImageAlphaLast);
                    image = CGImageCreate(width,height,8,32,width*4,space,alpha | kCGBitmapByteOrder32Big,
                                          provider,NULL,false,kCGRenderingIntentDefault);
                    CGColorSpaceRelease(space);
                    CGDataProviderRelease(provider);
                }
                dispatch_async(dispatch_get_main_queue(), ^{
                    if (activeMarkup == sheet) {
                        if (image) {
                            canvas.photo = [[NSImage alloc] initWithCGImage:image size:
                                NSMakeSize(CGImageGetWidth(image), CGImageGetHeight(image))];
                            canvas.needsDisplay = YES;
                        } else {
                            NSBeep();
                            [sheet cancelOperation:nil];
                        }
                    }
                    if (image) CGImageRelease(image);
                });
            }
        });
        return true;
    }
}
