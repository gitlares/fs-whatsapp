#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// The message composer of an open chat: an NSTextView inside the system's own
// Liquid Glass capsule (NSGlassEffectView), as Messages draws it on macOS 26.
// No alpha or tint is chosen here: the system decides the glass. Rust keeps
// the draft, the caret and every action. AppKit gives the text its spell
// checking, dictation, the emoji picker, text replacement, writing direction,
// undo and accessibility. The buttons are ordinary keyboard-accessible
// NSButtons with the same SVGs. Their actions go back to the draft owner.

typedef struct {
    const uint8_t *ptr;
    size_t len;
} FSCStr;

typedef struct {
    double rect[4];  // logical points, in the window
    uint8_t ink[4], fill[4];
    uint8_t circle, ring, action;
    double icon_size;
    FSCStr tooltip, icon;
} FSCButton;

typedef struct {
    double ppp;
    double pill[4], text[4];
    double radius, font, inset, emoji_scale, ring_width;
    uint8_t ink[4], dim[4], accent[4];
    uint8_t focus, enter_sends, suggestions, set_selection;
    uint64_t generation;
    uint64_t sel_start, sel_len;
    FSCStr hint, label, text_value, insert;
    FSCStr menu[4];
} FSCFrame;

typedef struct {
    uint64_t start, len;
    uint8_t flags;
} FSCSpan;

typedef void (*FSCNotify)(int kind, const uint8_t *bytes, size_t len, int64_t a, int64_t b);
typedef size_t (*FSCSpans)(const uint8_t *bytes, size_t len, FSCSpan *out, size_t cap);

enum { FSCBold = 1, FSCItalic = 2, FSCStrike = 4, FSCMono = 8, FSCMarker = 16, FSCEmoji = 32 };
// Notification kinds.
enum {
    FSCText = 0, FSCSelection = 1, FSCKey = 2, FSCFocusGained = 4, FSCFocusLost = 5,
    FSCPaste = 6, FSCHeight = 7, FSCFormat = 9, FSCClick = 10
};

static NSColor *ccol(const uint8_t *c) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:c[3] / 255.0];
}

static NSString *cstr(FSCStr s) {
    if (!s.ptr || !s.len) return @"";
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}

@class FSComposerView;

// Word, Excel, Numbers and Keynote add a picture of the text they copy. The
// text is what was copied then. A picture copied in a browser may carry its
// address, which is not.
static BOOL FSBoardIsText(NSPasteboard *board) {
    if (![board availableTypeFromArray:@[NSPasteboardTypeRTF, NSPasteboardTypeRTFD, NSPasteboardTypeHTML]]) return NO;
    NSString *text = [[board stringForType:NSPasteboardTypeString]
        stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (!text.length) return NO;
    BOOL address = [text rangeOfCharacterFromSet:NSCharacterSet.whitespaceAndNewlineCharacterSet].location == NSNotFound &&
                   [NSURL URLWithString:text].scheme.length > 0;
    return !address;
}

bool fs_clipboard_is_text(void) { return FSBoardIsText(NSPasteboard.generalPasteboard); }

// The text. Subclassed for the keys that cross to Rust, the paste of a picture
// or a file, and the placeholder.
@interface FSComposerText : NSTextView <NSTextViewDelegate>
@property(nonatomic) FSCNotify notifyRust;
@property(nonatomic) FSCSpans spansRust;
@property(nonatomic, strong) NSColor *ink, *dim;
@property(nonatomic, strong) NSString *hint;
@property(nonatomic) CGFloat fontSize, emojiScale;
@property(nonatomic) BOOL enterSends, suggestions, programmatic, silent;
@property(nonatomic, strong) NSUndoManager *ownUndo;
@property(nonatomic) NSRange lastSelection;
@property(nonatomic) NSEventModifierFlags keyFlags;
@property(nonatomic) BOOL inKey;
@property(nonatomic, strong) NSPasteboard *board;  // the demo's checks only
@property(nonatomic) int pastes;
@property(nonatomic, strong) NSString *lastSent;
@property(nonatomic) double lastUsed, lastLine;
@property(nonatomic, weak) NSView *hostView;
@property(nonatomic, strong) NSArray<NSString *> *menuTitles;
- (void)restyle;
- (void)reportHeight;
@end

@implementation FSComposerText
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }

- (NSDictionary *)baseAttributes {
    NSMutableParagraphStyle *para = [NSMutableParagraphStyle new];
    para.baseWritingDirection = NSWritingDirectionNatural;
    para.alignment = NSTextAlignmentNatural;
    return @{NSFontAttributeName: [NSFont systemFontOfSize:self.fontSize],
             NSForegroundColorAttributeName: self.ink ?: NSColor.labelColor,
             NSParagraphStyleAttributeName: para};
}

- (NSFont *)styledFont:(NSInteger)flags size:(CGFloat)size {
    NSFont *font;
    if (flags & FSCMono) {
        font = [NSFont monospacedSystemFontOfSize:size * 0.95 weight:NSFontWeightRegular];
    } else {
        font = [NSFont systemFontOfSize:size weight:(flags & FSCBold) ? NSFontWeightBold : NSFontWeightRegular];
        if (flags & FSCItalic) {
            NSFontDescriptor *d = [font.fontDescriptor fontDescriptorWithSymbolicTraits:
                font.fontDescriptor.symbolicTraits | NSFontDescriptorTraitItalic];
            font = [NSFont fontWithDescriptor:d size:size] ?: font;
        }
    }
    return font;
}

// Styles the draft in place: the marks stay in the text, dimmed, and the
// emoji are drawn at their larger size. Attribute changes are not undoable.
- (void)restyle {
    if (self.hasMarkedText || !self.spansRust) return;
    NSTextStorage *storage = self.textStorage;
    NSUInteger length = storage.length;
    NSString *value = self.string;
    NSData *utf8 = [value dataUsingEncoding:NSUTF8StringEncoding];
    size_t cap = 64;
    FSCSpan *spans = malloc(cap * sizeof(FSCSpan));
    size_t count = self.spansRust(utf8.bytes, utf8.length, spans, cap);
    if (count > cap) {
        cap = count;
        spans = realloc(spans, cap * sizeof(FSCSpan));
        count = self.spansRust(utf8.bytes, utf8.length, spans, cap);
    }
    NSDictionary *base = [self baseAttributes];
    [storage beginEditing];
    [storage setAttributes:base range:NSMakeRange(0, length)];
    for (size_t i = 0; i < count && i < cap; i++) {
        FSCSpan s = spans[i];
        if (s.start + s.len > length || (s.flags & FSCEmoji)) continue;
        NSRange range = NSMakeRange(s.start, s.len);
        [storage addAttribute:NSFontAttributeName value:[self styledFont:s.flags size:self.fontSize] range:range];
        if (s.flags & FSCStrike)
            [storage addAttribute:NSStrikethroughStyleAttributeName value:@(NSUnderlineStyleSingle) range:range];
        if (s.flags & FSCMarker)
            [storage addAttribute:NSForegroundColorAttributeName
                            value:[(self.ink ?: NSColor.labelColor) colorWithAlphaComponent:0.6] range:range];
    }
    for (size_t i = 0; i < count && i < cap; i++) {
        FSCSpan s = spans[i];
        if (s.start + s.len > length || !(s.flags & FSCEmoji)) continue;
        NSRange range = NSMakeRange(s.start, s.len);
        NSFont *font = [storage attribute:NSFontAttributeName atIndex:range.location effectiveRange:NULL];
        [storage addAttribute:NSFontAttributeName
                        value:[NSFont fontWithDescriptor:font.fontDescriptor size:font.pointSize * self.emojiScale]
                        range:range];
    }
    [storage endEditing];
    free(spans);
    self.typingAttributes = base;
}

- (void)reportHeight {
    NSLayoutManager *layout = self.layoutManager;
    [layout ensureLayoutForTextContainer:self.textContainer];
    double used = NSHeight([layout usedRectForTextContainer:self.textContainer]);
    double line = [layout defaultLineHeightForFont:[NSFont systemFontOfSize:self.fontSize]];
    if (fabs(used - self.lastUsed) < 0.01 && fabs(line - self.lastLine) < 0.01) return;
    self.lastUsed = used;
    self.lastLine = line;
    if (self.notifyRust) self.notifyRust(FSCHeight, NULL, 0, llround(used * 1000), llround(line * 1000));
}

- (void)report:(int)kind {
    if (self.hasMarkedText || self.programmatic || !self.notifyRust) return;
    NSString *value = self.string;
    NSRange sel = self.selectedRange;
    if (kind == FSCSelection && self.lastSent && [self.lastSent isEqualToString:value] &&
        NSEqualRanges(sel, self.lastSelection)) return;
    self.lastSent = value;
    self.lastSelection = sel;
    const char *bytes = value.UTF8String;
    self.notifyRust(kind, (const uint8_t *)bytes, strlen(bytes), sel.location, sel.length);
}

- (void)didChangeText {
    [super didChangeText];
    [self restyle];
    [self reportHeight];
    [self report:FSCText];
    [self setNeedsDisplay:YES];
}

- (void)setSelectedRanges:(NSArray<NSValue *> *)ranges affinity:(NSSelectionAffinity)affinity stillSelecting:(BOOL)still {
    [super setSelectedRanges:ranges affinity:affinity stillSelecting:still];
    if (!still) [self report:FSCSelection];
}

- (BOOL)becomeFirstResponder {
    BOOL ok = [super becomeFirstResponder];
    if (ok && !self.silent && self.notifyRust) self.notifyRust(FSCFocusGained, NULL, 0, 0, 0);
    return ok;
}
- (BOOL)resignFirstResponder {
    BOOL ok = [super resignFirstResponder];
    if (ok && !self.silent && self.notifyRust) self.notifyRust(FSCFocusLost, NULL, 0, 0, 0);
    return ok;
}

- (NSUndoManager *)undoManagerForTextView:(NSTextView *)view { return self.ownUndo; }
- (NSUndoManager *)undoManager { return self.ownUndo ?: [super undoManager]; }

// Files and pictures belong to the window's drop target, not to the text.
- (NSArray<NSPasteboardType> *)acceptableDragTypes { return @[NSPasteboardTypeString]; }
- (NSArray<NSPasteboardType> *)readablePasteboardTypes { return @[NSPasteboardTypeString]; }

// Whether the clipboard goes to the attachments and not into the text.
static BOOL FSBoardAttaches(NSPasteboard *board) {
    BOOL files = [board canReadObjectForClasses:@[NSURL.class]
                                        options:@{NSPasteboardURLReadingFileURLsOnlyKey: @YES}];
    BOOL image = [board availableTypeFromArray:@[NSPasteboardTypePNG, NSPasteboardTypeTIFF, @"public.jpeg"]] != nil;
    return files || (image && !FSBoardIsText(board));
}

// AppKit only offers Paste for the types the text itself reads.
- (BOOL)validateUserInterfaceItem:(id<NSValidatedUserInterfaceItem>)item {
    SEL action = item.action;
    if ((action == @selector(paste:) || action == @selector(pasteAsPlainText:) || action == @selector(pasteAsRichText:)) &&
        self.isEditable && FSBoardAttaches(self.board ?: NSPasteboard.generalPasteboard))
        return YES;
    return [super validateUserInterfaceItem:item];
}

- (void)paste:(id)sender {
    NSPasteboard *board = self.board ?: NSPasteboard.generalPasteboard;
    if (FSBoardAttaches(board)) {
        self.pastes++;
        if (self.notifyRust) self.notifyRust(FSCPaste, NULL, 0, 0, 0);
        // A copied file or picture only carries its name as text: that stays out.
        return;
    }
    // Inserted here: AppKit's own plain paste ignores a board other than the
    // general one and leaves the field untouched with these readable types.
    NSString *text = [board stringForType:NSPasteboardTypeString];
    if (!text.length || !self.isEditable) return;
    text = [text stringByReplacingOccurrencesOfString:@"\r\n" withString:@"\n"];
    text = [text stringByReplacingOccurrencesOfString:@"\r" withString:@"\n"];
    [self breakUndoCoalescing];
    [self insertText:text replacementRange:self.selectedRange];
    [self breakUndoCoalescing];
    [self scrollRangeToVisible:self.selectedRange];
}

- (void)pasteAsPlainText:(id)sender { [self paste:sender]; }

- (void)pasteAsRichText:(id)sender { [self paste:sender]; }

- (void)forwardKey:(int)key modifiers:(NSEventModifierFlags)flags {
    int mask = 0;
    if (flags & NSEventModifierFlagShift) mask |= 1;
    if (flags & NSEventModifierFlagControl) mask |= 2;
    if (flags & NSEventModifierFlagOption) mask |= 4;
    if (flags & NSEventModifierFlagCommand) mask |= 8;
    if (self.notifyRust) self.notifyRust(FSCKey, NULL, 0, key, mask);
}

- (void)doCommandBySelector:(SEL)command {
    if (self.hasMarkedText) {
        [super doCommandBySelector:command];
        return;
    }
    // The modifiers of the key being handled, not of the last event the app dequeued.
    NSEventModifierFlags flags = self.inKey ? self.keyFlags
        : NSApp.currentEvent.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask;
    BOOL shift = flags & NSEventModifierFlagShift, alt = flags & NSEventModifierFlagOption,
         cmd = flags & NSEventModifierFlagCommand, ctrl = flags & NSEventModifierFlagControl;
    if (command == @selector(insertNewline:) || command == @selector(insertLineBreak:) ||
        command == @selector(insertNewlineIgnoringFieldEditor:)) {
        BOOL plain = !shift && !alt && !cmd && !ctrl;
        // A suggestion list takes a plain Enter first.
        if (self.suggestions && plain) { [self forwardKey:3 modifiers:flags]; return; }
        if (self.enterSends) {
            if (plain) { [self forwardKey:3 modifiers:flags]; return; }
        } else if (cmd) {
            [self forwardKey:3 modifiers:flags];
            return;
        }
        [super doCommandBySelector:@selector(insertNewlineIgnoringFieldEditor:)];
        return;
    }
    if (command == @selector(cancelOperation:)) { [self forwardKey:4 modifiers:flags]; return; }
    if (command == @selector(insertTab:)) { [self forwardKey:5 modifiers:flags & ~NSEventModifierFlagShift]; return; }
    if (command == @selector(insertBacktab:)) { [self forwardKey:5 modifiers:flags | NSEventModifierFlagShift]; return; }
    if ((command == @selector(moveUp:) || command == @selector(moveDown:)) && !ctrl && !cmd && !alt && !shift) {
        BOOL up = command == @selector(moveUp:);
        if (self.suggestions || (up && self.string.length == 0)) {
            [self forwardKey:up ? 1 : 2 modifiers:flags];
            return;
        }
    }
    [super doCommandBySelector:command];
}

// Shortcuts the text does not own belong to the window's own (Command+K,
// Command+F, Option+Up to switch chats, ...).
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    NSEventModifierFlags flags = event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask;
    if ((flags & NSEventModifierFlagCommand) && !self.hasMarkedText) {
        NSString *key = event.charactersIgnoringModifiers.lowercaseString;
        if (self.window.firstResponder == self && !self.enterSends && (event.keyCode == 36 || event.keyCode == 76) &&
            !(flags & (NSEventModifierFlagOption | NSEventModifierFlagShift))) {
            [self forwardKey:3 modifiers:flags];
            return YES;
        }
        BOOL editing = [@"acvxz" containsString:key] && key.length == 1;
        BOOL navigating = event.keyCode == 123 || event.keyCode == 124 || event.keyCode == 125 ||
                          event.keyCode == 126 || event.keyCode == 51 || event.keyCode == 117;
        BOOL system = (flags & NSEventModifierFlagControl) && event.keyCode == 49;  // emoji picker
        if (!editing && !navigating && !system && self.hostView && self.window.firstResponder == self) {
            [self.hostView keyDown:event];
            return YES;
        }
    }
    return [super performKeyEquivalent:event];
}

- (void)keyDown:(NSEvent *)event {
    NSEventModifierFlags flags = event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask;
    // Option+Up and Option+Down switch chats without leaving the composer.
    if ((flags & NSEventModifierFlagOption) && !(flags & NSEventModifierFlagCommand) && !self.hasMarkedText &&
        (event.keyCode == 125 || event.keyCode == 126) && self.hostView) {
        [self.hostView keyDown:event];
        return;
    }
    self.keyFlags = flags;
    self.inKey = YES;
    [super keyDown:event];
    self.inKey = NO;
}

- (NSMenu *)menuForEvent:(NSEvent *)event {
    NSMenu *menu = [super menuForEvent:event];
    if (self.menuTitles.count == 4 && ![menu itemWithTag:9100]) {
        [menu addItem:NSMenuItem.separatorItem];
        for (NSInteger i = 0; i < 4; i++) {
            NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:self.menuTitles[i]
                                                          action:@selector(formatSelection:) keyEquivalent:@""];
            item.tag = 9100 + i;
            item.target = self;
            [menu addItem:item];
        }
    }
    return menu;
}

- (void)formatSelection:(NSMenuItem *)item {
    if (self.notifyRust) self.notifyRust(FSCFormat, NULL, 0, item.tag - 9100, 0);
}

- (BOOL)validateMenuItem:(NSMenuItem *)item {
    if (item.action == @selector(formatSelection:)) return self.selectedRange.length > 0;
    if (item.action == @selector(paste:) || item.action == @selector(pasteAsPlainText:) ||
        item.action == @selector(pasteAsRichText:))
        return [self validateUserInterfaceItem:item];
    return [super validateMenuItem:item];
}

- (void)drawRect:(NSRect)dirty {
    [super drawRect:dirty];
    if (self.string.length == 0 && !self.hasMarkedText && self.hint.length) {
        NSPoint origin = self.textContainerOrigin;
        CGFloat pad = self.textContainer.lineFragmentPadding;
        NSRect rect = NSMakeRect(origin.x + pad, origin.y, NSWidth(self.bounds) - origin.x - pad, 200);
        NSMutableParagraphStyle *para = [NSMutableParagraphStyle new];
        para.lineBreakMode = NSLineBreakByTruncatingTail;
        [self.hint drawInRect:rect withAttributes:@{
            NSFontAttributeName: [NSFont systemFontOfSize:self.fontSize],
            NSForegroundColorAttributeName: self.dim ?: NSColor.placeholderTextColor,
            NSParagraphStyleAttributeName: para}];
    }
}
@end

@interface FSComposerIcon : NSButton
@property(nonatomic) uint64_t iconKey;
@property(nonatomic) FSCNotify notify;
@end
@implementation FSComposerIcon
- (void)invoke:(id)sender {
    if (self.notify) self.notify(FSCClick, NULL, 0, self.tag, 0);
}
@end

@interface FSComposerBody : NSView
@property(nonatomic, strong) NSScrollView *scroll;
@property(nonatomic, strong) FSComposerText *text;
@property(nonatomic, strong) NSMutableArray<FSComposerIcon *> *icons;
@end
@implementation FSComposerBody
- (BOOL)isFlipped { return YES; }
- (NSView *)hitTest:(NSPoint)point {
    NSView *hit = [super hitTest:point];
    return hit == self ? nil : hit;
}
@end

API_AVAILABLE(macos(26.0))
@interface FSComposerGlass : NSGlassEffectView
@end
@implementation FSComposerGlass
- (NSView *)hitTest:(NSPoint)point {
    NSView *hit = [super hitTest:point];
    return (hit == self || hit == self.contentView) ? nil : hit;
}
@end

static FSComposerBody *composerBody(NSView *glass) {
    if (@available(macOS 26.0, *)) {
        return (FSComposerBody *)((NSGlassEffectView *)glass).contentView;
    }
    return (FSComposerBody *)glass.subviews.firstObject;
}
static char composerKey;

static void composer_remove(NSView *host, NSWindow *window) {
    NSView *glass = objc_getAssociatedObject(host, &composerKey);
    if (!glass) return;
    FSComposerBody *body = composerBody(glass);
    body.text.notifyRust = NULL;
    body.text.spansRust = NULL;
    body.text.silent = YES;
    if (window.firstResponder == body.text) [window makeFirstResponder:host];
    body.text.silent = NO;
    body.text.delegate = nil;
    [glass removeFromSuperview];
    objc_setAssociatedObject(host, &composerKey, nil, OBJC_ASSOCIATION_ASSIGN);
}

void fs_composer_remove(void *hostView) {
    NSView *host = (__bridge NSView *)hostView;
    composer_remove(host, host.window);
}

static NSRect to_host(NSView *host, const double *r, CGFloat scale) {
    NSRect rect = NSMakeRect(r[0] * scale, r[1] * scale, r[2] * scale, r[3] * scale);
    if (!host.isFlipped) rect.origin.y = NSHeight(host.bounds) - NSMaxY(rect);
    return rect;
}

static NSRange clamp_range(NSString *s, uint64_t start, uint64_t len) {
    NSUInteger n = s.length;
    start = MIN(start, n);
    len = MIN(len, n - start);
    return NSMakeRange(start, len);
}

// Shows, moves or removes the capsule. Older Macs use the native popover material.
bool fs_composer(void *hostView, const FSCFrame *f, const FSCButton *buttons, size_t count, FSCNotify notify,
                 FSCSpans spans) {
    NSView *host = (__bridge NSView *)hostView;
    NSWindow *window = host.window;
    if (!f || !window) {
        composer_remove(host, window);
        return true;
    }
    NSView *glass = objc_getAssociatedObject(host, &composerKey);
    FSComposerBody *body;
    FSComposerText *text;
    CGFloat scale = f->ppp / window.backingScaleFactor;
    if (!glass) {
        body = [[FSComposerBody alloc] initWithFrame:NSZeroRect];
        body.icons = [NSMutableArray new];
        NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSZeroRect];
        scroll.drawsBackground = NO;
        scroll.borderType = NSNoBorder;
        scroll.hasVerticalScroller = YES;
        scroll.hasHorizontalScroller = NO;
        scroll.autohidesScrollers = YES;
        scroll.scrollerStyle = NSScrollerStyleOverlay;
        scroll.verticalScrollElasticity = NSScrollElasticityNone;
        text = [[FSComposerText alloc] initWithFrame:NSMakeRect(0, 0, 100, 20)];
        text.delegate = text;
        text.richText = NO;
        text.importsGraphics = NO;
        text.allowsUndo = YES;
        text.drawsBackground = NO;
        text.verticallyResizable = YES;
        text.horizontallyResizable = NO;
        text.autoresizingMask = NSViewWidthSizable;
        text.maxSize = NSMakeSize(CGFLOAT_MAX, CGFLOAT_MAX);
        text.textContainer.widthTracksTextView = YES;
        text.textContainer.lineFragmentPadding = 0;
        text.continuousSpellCheckingEnabled = YES;
        text.grammarCheckingEnabled = NO;
        text.automaticQuoteSubstitutionEnabled = NO;
        text.automaticDashSubstitutionEnabled = NO;
        text.automaticTextReplacementEnabled = YES;
        text.automaticLinkDetectionEnabled = NO;
        text.automaticDataDetectionEnabled = NO;
        text.usesFontPanel = NO;
        text.usesRuler = NO;
        text.smartInsertDeleteEnabled = YES;
        text.ownUndo = [NSUndoManager new];
        text.hostView = host;
        scroll.documentView = text;
        body.scroll = scroll;
        body.text = text;
        [body addSubview:scroll];
        if (@available(macOS 26.0, *)) {
            FSComposerGlass *effect = [[FSComposerGlass alloc] initWithFrame:NSZeroRect];
            effect.contentView = body;
            glass = effect;
        } else {
            NSVisualEffectView *material = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
            material.blendingMode = NSVisualEffectBlendingModeWithinWindow;
            material.material = NSVisualEffectMaterialPopover;
            material.wantsLayer = YES;
            material.layer.masksToBounds = YES;
            [material addSubview:body];
            glass = material;
        }
        [host addSubview:glass];
        objc_setAssociatedObject(host, &composerKey, glass, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    body = composerBody(glass);
    text = body.text;
    text.notifyRust = notify;
    text.spansRust = spans;

    NSRect pill = to_host(host, f->pill, scale);
    if (!NSEqualRects(glass.frame, pill)) glass.frame = pill;
    CGFloat radius = MIN(f->radius * scale, NSHeight(pill) / 2);
    if (@available(macOS 26.0, *)) {
        ((NSGlassEffectView *)glass).cornerRadius = radius;
    } else {
        glass.layer.cornerRadius = radius;
    }
    body.frame = NSMakeRect(0, 0, NSWidth(pill), NSHeight(pill));

    // The text, in the capsule's own top-left space.
    NSRect field = NSMakeRect((f->text[0] - f->pill[0]) * scale, (f->text[1] - f->pill[1]) * scale,
                              f->text[2] * scale, f->text[3] * scale);
    if (!NSEqualRects(body.scroll.frame, field)) body.scroll.frame = field;

    BOOL restyle = NO;
    CGFloat font = f->font * scale;
    NSColor *ink = ccol(f->ink);
    if (text.fontSize != font || ![text.ink isEqual:ink] || text.emojiScale != f->emoji_scale) {
        text.fontSize = font;
        text.emojiScale = f->emoji_scale;
        text.ink = ink;
        text.insertionPointColor = ink;
        restyle = YES;
    }
    text.dim = ccol(f->dim);
    NSString *hint = cstr(f->hint);
    if (![text.hint isEqualToString:hint]) { text.hint = hint; [text setNeedsDisplay:YES]; }
    text.enterSends = f->enter_sends;
    text.suggestions = f->suggestions;
    NSString *label = cstr(f->label);
    if (![text.accessibilityLabel isEqualToString:label]) [text setAccessibilityLabel:label];
    NSArray *menu = @[cstr(f->menu[0]), cstr(f->menu[1]), cstr(f->menu[2]), cstr(f->menu[3])];
    text.menuTitles = menu;
    CGFloat inset = f->inset * scale;
    if (text.textContainerInset.height != inset) text.textContainerInset = NSMakeSize(0, inset);
    text.minSize = NSMakeSize(0, NSHeight(field));
    if (NSWidth(text.frame) != NSWidth(field)) text.frame = NSMakeRect(0, 0, NSWidth(field), MAX(NSHeight(text.frame), NSHeight(field)));

    // The draft. The text the person is composing (marked) is never replaced.
    static const void *generationKey = &generationKey;
    NSNumber *known = objc_getAssociatedObject(text, generationKey);
    NSString *value = cstr(f->text_value);
    text.programmatic = YES;
    if (!text.hasMarkedText && ![text.string isEqualToString:value]) {
        if (!known || known.unsignedLongLongValue != f->generation) {
            text.string = value;
            [text.ownUndo removeAllActions];
        } else if ([text shouldChangeTextInRange:NSMakeRange(0, text.string.length) replacementString:value]) {
            [text.textStorage replaceCharactersInRange:NSMakeRange(0, text.string.length) withString:value];
            [text didChangeText];
        }
        restyle = YES;
    } else if (known && known.unsignedLongLongValue != f->generation) {
        [text.ownUndo removeAllActions];
    }
    objc_setAssociatedObject(text, generationKey, @(f->generation), OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    if (f->set_selection && !text.hasMarkedText) {
        text.selectedRange = clamp_range(text.string, f->sel_start, f->sel_len);
        text.lastSent = text.string;
        text.lastSelection = text.selectedRange;
    }
    if (restyle) [text restyle];
    text.programmatic = NO;
    [text reportHeight];
    NSString *insert = cstr(f->insert);
    if (insert.length && !text.hasMarkedText) {
        [text insertText:insert replacementRange:text.selectedRange];
    }

    // The buttons: pictures and a tint, drawn over the glass.
    while (body.icons.count > count) {
        [body.icons.lastObject removeFromSuperview];
        [body.icons removeLastObject];
    }
    for (size_t i = 0; i < count; i++) {
        const FSCButton *b = &buttons[i];
        FSComposerIcon *icon;
        if (i < body.icons.count) {
            icon = body.icons[i];
        } else {
            icon = [[FSComposerIcon alloc] initWithFrame:NSZeroRect];
            icon.wantsLayer = YES;
            icon.title = @"";
            icon.bordered = NO;
            icon.imagePosition = NSImageOnly;
            icon.imageScaling = NSImageScaleNone;
            icon.target = icon;
            icon.action = @selector(invoke:);
            [body addSubview:icon];
            [body.icons addObject:icon];
        }
        NSRect r = NSMakeRect((b->rect[0] - f->pill[0]) * scale, (b->rect[1] - f->pill[1]) * scale,
                              b->rect[2] * scale, b->rect[3] * scale);
        if (!NSEqualRects(icon.frame, r)) icon.frame = r;
        icon.notify = notify;
        icon.tag = b->action;
        uint64_t key = ((uint64_t)(uintptr_t)b->icon.ptr << 8) ^ b->icon.len ^ (uint64_t)llround(b->icon_size * scale * 100);
        if (icon.iconKey != key) {
            NSImage *image = [[NSImage alloc] initWithData:[NSData dataWithBytes:b->icon.ptr length:b->icon.len]];
            image.template = YES;
            image.size = NSMakeSize(b->icon_size * scale, b->icon_size * scale);
            icon.image = image;
            icon.iconKey = key;
        }
        icon.contentTintColor = ccol(b->ink);
        icon.layer.backgroundColor = b->fill[3] ? ccol(b->fill).CGColor : NULL;
        icon.layer.cornerRadius = b->circle ? MIN(r.size.width, r.size.height) / 2 : 0;
        icon.layer.borderWidth = b->ring ? f->ring_width * scale : 0;
        icon.layer.borderColor = b->ring ? ccol(f->accent).CGColor : NULL;
        NSString *tip = cstr(b->tooltip);
        if (![icon.toolTip isEqualToString:tip]) { icon.toolTip = tip; [icon setAccessibilityLabel:tip]; }
    }

    // Respect focus that moved to a sibling control.
    text.silent = YES;
    if (f->focus) {
        if (window.isKeyWindow && window.firstResponder != text) [window makeFirstResponder:text];
    } else if (window.firstResponder == text) {
        [window makeFirstResponder:host];
    }
    text.silent = NO;
    return true;
}

// The capsule as drawn, for the demo's screenshots and probes: premultiplied
// RGBA at the window's pixel scale, origin in the window's pixels. A cached
// capture flattens the system's glass, so only the layout is evidence.
bool fs_composer_snapshot(void *hostView, uint8_t **rgba, int32_t *w, int32_t *h, int32_t *x, int32_t *y) {
    NSView *host = (__bridge NSView *)hostView;
    NSView *view = objc_getAssociatedObject(host, &composerKey);
    if (!view || view.hidden || !host.window) return false;
    CGFloat backing = host.window.backingScaleFactor;
    NSRect bounds = view.bounds;
    NSBitmapImageRep *rep = [view bitmapImageRepForCachingDisplayInRect:bounds];
    [view cacheDisplayInRect:bounds toBitmapImageRep:rep];
    int width = (int)rep.pixelsWide, height = (int)rep.pixelsHigh;
    size_t bytes = (size_t)width * height * 4;
    uint8_t *out = malloc(bytes);
    CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
    CGContextRef cg = CGBitmapContextCreate(out, width, height, 8, width * 4, space,
                                            kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    CGContextClearRect(cg, CGRectMake(0, 0, width, height));
    CGContextDrawImage(cg, CGRectMake(0, 0, width, height), rep.CGImage);
    CGContextRelease(cg);
    NSRect frame = view.frame;
    CGFloat top = host.isFlipped ? NSMinY(frame) : NSHeight(host.bounds) - NSMaxY(frame);
    *rgba = out;
    *w = width;
    *h = height;
    *x = (int32_t)lrint(NSMinX(frame) * backing);
    *y = (int32_t)lrint(top * backing);
    return true;
}

void fs_composer_free(uint8_t *rgba) { free(rgba); }

static void probe_key(NSWindow *window, unsigned short code, NSString *chars, NSEventModifierFlags flags) {
    for (NSNumber *down in @[@YES, @NO]) {
        NSEvent *event = [NSEvent keyEventWithType:down.boolValue ? NSEventTypeKeyDown : NSEventTypeKeyUp
                                           location:NSZeroPoint modifierFlags:flags timestamp:NSProcessInfo.processInfo.systemUptime
                                       windowNumber:window.windowNumber context:nil characters:chars
                        charactersIgnoringModifiers:chars isARepeat:NO keyCode:code];
        [window sendEvent:event];
    }
}

// Drives the live capsule with real events, for the demo's checks only
// (`FS_WHATS_COMPOSER_PROBE`). Step 1 types a draft with every kind of
// formatting and an emoji, one character at a time, and reports what AppKit
// holds; step 2 sends Shift+Return and Option+Return (new lines), then the
// text's own height; step 3 sends a plain Return. Returns a line of facts.
int fs_composer_probe(void *hostView, int step, char *out, size_t cap) {
    NSView *host = (__bridge NSView *)hostView;
    NSView *glass = objc_getAssociatedObject(host, &composerKey);
    NSWindow *window = host.window;
    if (!glass || !window) return snprintf(out, cap, "no capsule");
    FSComposerText *text = composerBody(glass).text;
    NSMutableString *report = [NSMutableString new];
    if (step == 1) {
        [window makeKeyAndOrderFront:nil];
        [window makeFirstResponder:text];
        for (NSString *piece in @[@"hola ", @"*negrita* ", @"_it_ ", @"~tach~ ", @"`mono` ", @"😀", @" :D"]) {
            for (NSUInteger i = 0; i < piece.length;) {
                NSRange r = [piece rangeOfComposedCharacterSequenceAtIndex:i];
                [text insertText:[piece substringWithRange:r] replacementRange:text.selectedRange];
                i = NSMaxRange(r);
            }
        }
        [report appendFormat:@"first=%d key=%d string=%@ ", window.firstResponder == text, window.isKeyWindow, text.string];
        NSTextStorage *s = text.textStorage;
        NSString *str = text.string;
        NSRange bold = [str rangeOfString:@"negrita"], ital = NSMakeRange([str rangeOfString:@"_it_"].location + 1, 2), tach = [str rangeOfString:@"tach"],
                mono = [str rangeOfString:@"mono"], emoji = [str rangeOfString:@"😀"], mark = [str rangeOfString:@"*"];
        NSFont *plain = [s attribute:NSFontAttributeName atIndex:0 effectiveRange:NULL];
        NSFont *fb = [s attribute:NSFontAttributeName atIndex:bold.location effectiveRange:NULL];
        NSFont *fi = [s attribute:NSFontAttributeName atIndex:ital.location effectiveRange:NULL];
        NSFont *fm = [s attribute:NSFontAttributeName atIndex:mono.location effectiveRange:NULL];
        NSFont *fe = [s attribute:NSFontAttributeName atIndex:emoji.location effectiveRange:NULL];
        NSNumber *strike = [s attribute:NSStrikethroughStyleAttributeName atIndex:tach.location effectiveRange:NULL];
        NSColor *dim = [s attribute:NSForegroundColorAttributeName atIndex:mark.location effectiveRange:NULL];
        [report appendFormat:@"plain=%.1f bold=%d italic=%d strike=%d mono=%d emoji=%.1f marker_alpha=%.2f",
            plain.pointSize, (int)(fb.fontDescriptor.symbolicTraits & NSFontDescriptorTraitBold) != 0,
            (int)(fi.fontDescriptor.symbolicTraits & NSFontDescriptorTraitItalic) != 0, strike.intValue != 0,
            fm.isFixedPitch, fe.pointSize, dim.alphaComponent];
    } else if (step == 2) {
        double before = text.lastUsed;
        probe_key(window, 36, @"\r", NSEventModifierFlagShift);
        probe_key(window, 36, @"\r", NSEventModifierFlagOption);
        [report appendFormat:@"lines before=%.1f after=%.1f newlines=%d string_len=%lu", before, text.lastUsed,
            (int)[[text.string componentsSeparatedByString:@"\n"] count] - 1, (unsigned long)text.string.length];
    } else if (step == 3) {
        probe_key(window, 36, @"\r", 0);
        [report appendString:@"return sent"];
    } else if (step == 5) {
        // Pastes from a private pasteboard: text goes in as plain text, a
        // picture goes to the window's attachment path and leaves the text alone.
        [window makeFirstResponder:text];
        text.board = [NSPasteboard pasteboardWithUniqueName];
        [text.board declareTypes:@[NSPasteboardTypeString] owner:nil];
        [text.board setString:@"pegado" forType:NSPasteboardTypeString];
        [text paste:nil];
        NSString *afterText = [text.string copy];
        NSImage *image = [[NSImage alloc] initWithSize:NSMakeSize(4, 4)];
        [image lockFocus];
        [NSColor.redColor set];
        NSRectFill(NSMakeRect(0, 0, 4, 4));
        [image unlockFocus];
        text.board = [NSPasteboard pasteboardWithUniqueName];
        [text.board declareTypes:@[NSPasteboardTypeTIFF] owner:nil];
        [text.board setData:image.TIFFRepresentation forType:NSPasteboardTypeTIFF];
        [text paste:nil];
        [report appendFormat:@"text_paste=%@ after_picture=%@ picture_pastes=%d", afterText, text.string, text.pastes];
        [text.board releaseGlobally];
        text.board = nil;
    }
    return snprintf(out, cap, "%s", report.UTF8String);
}
