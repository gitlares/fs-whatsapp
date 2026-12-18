#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// Only the text area sits above Metal. The surrounding pill, magnifier and
// clear button remain part of the sidebar, including its system material.
@interface FSChatSearchCell : NSSearchFieldCell
@end
@implementation FSChatSearchCell
- (NSRect)searchTextRectForBounds:(NSRect)bounds { return bounds; }
- (NSRect)searchButtonRectForBounds:(NSRect)bounds { return NSZeroRect; }
- (NSRect)cancelButtonRectForBounds:(NSRect)bounds { return NSZeroRect; }
@end

typedef void (*SearchEvent)(const char *, size_t, int);
@interface FSChatSearch : NSSearchField <NSSearchFieldDelegate>
@property(nonatomic) SearchEvent notifyRust;
@end

@implementation FSChatSearch
+ (Class)cellClass { return FSChatSearchCell.class; }
// The first click belongs to the sidebar's existing focus and tab order.
- (NSView *)hitTest:(NSPoint)point {
    return self.currentEditor ? [super hitTest:point] : nil;
}
- (void)controlTextDidChange:(NSNotification *)note {
    NSTextView *editor = (NSTextView *)self.currentEditor;
    if (editor.hasMarkedText) return;
    NSString *value = editor.string ?: self.stringValue;
    self.notifyRust(value.UTF8String, [value lengthOfBytesUsingEncoding:NSUTF8StringEncoding], 0);
}

- (BOOL)control:(NSControl *)control textView:(NSTextView *)editor
    doCommandBySelector:(SEL)command {
    if (editor.hasMarkedText) return NO;
    int key;
    if (command == @selector(moveUp:)) key = 1;
    else if (command == @selector(moveDown:)) key = 2;
    else if (command == @selector(insertNewline:)) key = 3;
    else if (command == @selector(cancelOperation:)) key = 4;
    else if (command == @selector(insertTab:)) key = 5;
    else if (command == @selector(insertBacktab:)) key = 6;
    else return NO;
    self.notifyRust(NULL, 0, key);
    return YES;
}
@end

static char searchKeys[2];

static NSString *stringFromBytes(const char *bytes, size_t size) {
    return [[NSString alloc] initWithBytes:bytes length:size encoding:NSUTF8StringEncoding];
}

bool fs_chat_search(void *view, bool conversation, bool focus, const double *geometry, const char *bytes, size_t size,
                    const char *label, size_t length, const uint8_t *rgb, SearchEvent callback) {
    const void *key = &searchKeys[conversation];
    NSView *host = (__bridge NSView *)view;
    FSChatSearch *field = objc_getAssociatedObject(host, key);
    NSWindow *window = host.window;
    if (!geometry || !window) {
        if (field) {
            field.delegate = nil;
            if (field.currentEditor) [window makeFirstResponder:host];
            [field removeFromSuperview];
            objc_setAssociatedObject(host, key, nil, OBJC_ASSOCIATION_ASSIGN);
        }
        return false;
    }

    CGFloat scale = geometry[3] / window.backingScaleFactor;
    CGFloat y = geometry[1] * scale;
    if (!host.isFlipped) y = NSHeight(host.bounds) - y;
    NSRect rect = NSMakeRect(geometry[0]*scale, y - 10*scale, geometry[2]*scale, 20*scale);
    if (!field) {
        field = [[FSChatSearch alloc] initWithFrame:rect];
        field.bordered = NO;
        field.bezeled = NO;
        field.drawsBackground = NO;
        field.focusRingType = NSFocusRingTypeNone;
        field.placeholderString = @"";
        field.recentsAutosaveName = nil;
        field.maximumRecents = 0;
        field.usesSingleLineMode = YES;
        field.delegate = field;
        field.notifyRust = callback;
        [field setAccessibilityLabel:stringFromBytes(label, length)];
        [host addSubview:field];
        objc_setAssociatedObject(host, key, field, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    if (!NSEqualRects(field.frame, rect)) field.frame = rect;
    NSFont *font = [NSFont systemFontOfSize:14*scale];
    if (![field.font isEqual:font]) field.font = font;
    NSColor *ink = [NSColor colorWithSRGBRed:rgb[0]/255.0 green:rgb[1]/255.0
                                      blue:rgb[2]/255.0 alpha:1];
    if (![field.textColor isEqual:ink]) field.textColor = ink;
    if (!focus && field.currentEditor) [window makeFirstResponder:host];
    NSTextView *editor = (NSTextView *)field.currentEditor;
    if (!editor.hasMarkedText) {
        NSString *value = stringFromBytes(bytes, size);
        if (![(editor.string ?: field.stringValue) isEqualToString:value]) {
            field.stringValue = value;
            if (editor) editor.string = value;
        }
    }
    if (focus && !editor && window.isKeyWindow && [window makeFirstResponder:field]) {
        editor = (NSTextView *)field.currentEditor;
        editor.selectedRange = NSMakeRange(editor.string.length, 0);
    }
    return focus && field.currentEditor != nil;
}
