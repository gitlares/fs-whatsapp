#import <AppKit/AppKit.h>

// The label manager as a sheet over the main window: the system's own Liquid
// Glass behind it (NSGlassEffectView on macOS 26, an NSVisualEffectView sheet
// material before it), so no opacity or tint is chosen here. Rust owns the
// labels and applies every change; this file owns the sheet, the name fields,
// the colour choice and the focus. A snapshot of the labels arrives each frame
// and is drawn only when it changed; what the person does goes back through
// one callback as create, update, delete or close. The C mirror of these
// structs lives in label_manager.rs.

typedef struct {
    const uint8_t *ptr;
    size_t len;
} FSMStr;

typedef struct {
    FSMStr id, name, count;
    uint8_t rgb[3];
} FSMLabel;

enum { FSMTitle, FSMNote, FSMFull, FSMPlaceholder, FSMCreate, FSMEmpty, FSMRename, FSMDelete,
       FSMCustom, FSMClose, FSMColourFirst /* seven names */, FSMTextCount = FSMColourFirst + 7 };

typedef struct {
    uint8_t full;
    uint8_t new_rgb[3];
    uint32_t name_limit;
    const FSMLabel *labels;
    size_t count;
    uint64_t signature;
    FSMStr text[FSMTextCount];
} FSMState;

// kind: 1 create(a name, b hex), 2 update(a id, b name, c hex), 3 delete(a id), 4 close.
typedef void (*FSMNotify)(int kind, const uint8_t *a, size_t alen, const uint8_t *b, size_t blen,
                          const uint8_t *c, size_t clen);

static NSString *mstr(FSMStr s) {
    if (!s.ptr || !s.len) return @"";
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}

static const uint8_t kPresets[7][3] = {
    {0xff, 0x3b, 0x30}, {0xff, 0x95, 0x00}, {0xff, 0xcc, 0x00}, {0x34, 0xc7, 0x59},
    {0x00, 0x7a, 0xff}, {0xaf, 0x52, 0xde}, {0x8e, 0x8e, 0x93}};

static NSColor *rgbColor(const uint8_t *c) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:1];
}

static NSString *hexOf(const uint8_t *c) { return [NSString stringWithFormat:@"%02x%02x%02x", c[0], c[1], c[2]]; }

static BOOL isPreset(const uint8_t *c) {
    for (int i = 0; i < 7; i++)
        if (!memcmp(kPresets[i], c, 3)) return YES;
    return NO;
}

// One colour choice: a round swatch, or the wheel that opens the colour panel.
@interface FSMSwatch : NSButton {
@public
    uint8_t _rgb[3];
}
@property(nonatomic) BOOL chosen, wheel;
@end

@implementation FSMSwatch
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (NSSize)intrinsicContentSize { return NSMakeSize(18, 18); }
- (void)drawFocusRingMask { [[NSBezierPath bezierPathWithOvalInRect:NSInsetRect(self.bounds, 1, 1)] fill]; }
- (NSRect)focusRingMaskBounds { return self.bounds; }
- (void)drawRect:(NSRect)dirty {
    NSRect disc = NSInsetRect(self.bounds, 2, 2);
    if (self.wheel && !self.chosen) {
        NSPoint centre = NSMakePoint(NSMidX(disc), NSMidY(disc));
        CGFloat radius = NSWidth(disc) / 2;
        for (int i = 0; i < 36; i++) {
            NSBezierPath *wedge = [NSBezierPath bezierPath];
            [wedge moveToPoint:centre];
            [wedge appendBezierPathWithArcWithCenter:centre radius:radius startAngle:i * 10 endAngle:(i + 1) * 10 + 1];
            [wedge closePath];
            [[NSColor colorWithHue:i / 36.0 saturation:0.85 brightness:1 alpha:1] setFill];
            [wedge fill];
        }
    } else {
        [rgbColor(_rgb) setFill];
        [[NSBezierPath bezierPathWithOvalInRect:disc] fill];
    }
    if (self.chosen) {
        NSBezierPath *ring = [NSBezierPath bezierPathWithOvalInRect:NSInsetRect(self.bounds, 0.75, 0.75)];
        ring.lineWidth = 1.5;
        [NSColor.labelColor setStroke];
        [ring stroke];
    }
}
- (BOOL)accessibilityPerformPress { [self performClick:nil]; return YES; }
@end


static NSButton *findButton(NSView *view, SEL action, NSInteger tag) {
    if ([view isKindOfClass:NSButton.class] && ((NSButton *)view).action == action && ((NSButton *)view).tag == tag)
        return (NSButton *)view;
    for (NSView *child in view.subviews) {
        NSButton *found = findButton(child, action, tag);
        if (found) return found;
    }
    return nil;
}

static void forEachWheel(NSView *view, void (^visit)(FSMSwatch *)) {
    if ([view isKindOfClass:FSMSwatch.class] && ((FSMSwatch *)view).wheel) visit((FSMSwatch *)view);
    for (NSView *child in view.subviews) forEachWheel(child, visit);
}

@interface FSMField : NSTextField
@end
@implementation FSMField
@end

@interface FSManagerSheet : NSPanel
@end
@implementation FSManagerSheet
- (BOOL)canBecomeKeyWindow { return YES; }
@end

@interface FSManager : NSObject <NSTextFieldDelegate, NSWindowDelegate> {
@public
    uint8_t _newRGB[3], _editRGB[3];
}
@property(nonatomic) FSMNotify notify;
@property(nonatomic, strong) NSPanel *panel;
@property(nonatomic, weak) NSWindow *parent;
@property(nonatomic, strong) NSView *root;
@property(nonatomic, strong) NSVisualEffectView *material;
@property(nonatomic) uint64_t signature;
// What the person has typed and chosen, kept across a redraw.
@property(nonatomic, strong) NSString *draftName, *editName, *editing;
@property(nonatomic, copy) NSArray<NSDictionary *> *labels;
@property(nonatomic, copy) NSArray<NSString *> *text;
@property(nonatomic) BOOL full;
@property(nonatomic) uint32_t limit;
@property(nonatomic, strong) FSMField *draftField, *editField;
@property(nonatomic, strong) NSButton *createButton;
@property(nonatomic, strong) NSString *focusTarget;  // "new" or "edit" for after a redraw
@property(nonatomic) BOOL closing;
@property(nonatomic) BOOL colourOpen, panelNew;
- (void)apply:(const FSMState *)state;
@end

static FSManager *manager;

@implementation FSManager

- (NSString *)t:(int)i { return i < (int)self.text.count ? self.text[i] : @""; }

- (void)send:(int)kind a:(NSString *)a b:(NSString *)b c:(NSString *)c {
    if (!self.notify) return;
    NSData *da = [a ?: @"" dataUsingEncoding:NSUTF8StringEncoding];
    NSData *db = [b ?: @"" dataUsingEncoding:NSUTF8StringEncoding];
    NSData *dc = [c ?: @"" dataUsingEncoding:NSUTF8StringEncoding];
    self.notify(kind, da.bytes, da.length, db.bytes, db.length, dc.bytes, dc.length);
}

// The sheet's backdrop: glass on macOS 26, the sheet material before it.
- (NSView *)backdropFor:(NSView *)content {
    if (@available(macOS 26.0, *)) {
        NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:NSZeroRect];
        glass.contentView = content;
        glass.cornerRadius = 20;
        return glass;
    }
    NSVisualEffectView *effect = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
    effect.material = NSVisualEffectMaterialSheet;
    effect.blendingMode = NSVisualEffectBlendingModeBehindWindow;
    effect.state = NSVisualEffectStateActive;
    [effect addSubview:content];
    content.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    return effect;
}

static NSTextField *caption(NSString *string, NSFont *font, NSColor *colour, CGFloat width) {
    NSTextField *label = [NSTextField wrappingLabelWithString:string];
    label.font = font;
    label.textColor = colour;
    label.preferredMaxLayoutWidth = width;
    label.selectable = NO;
    NSSize fit = [label sizeThatFits:NSMakeSize(width, CGFLOAT_MAX)];
    label.frame = NSMakeRect(0, 0, width, ceil(fit.height));
    return label;
}

- (FSMSwatch *)swatch:(const uint8_t *)rgb wheel:(BOOL)wheel chosen:(BOOL)chosen name:(NSString *)name
               action:(SEL)action tag:(NSInteger)tag {
    FSMSwatch *s = [[FSMSwatch alloc] initWithFrame:NSMakeRect(0, 0, 18, 18)];
    s.title = @"";
    s.bordered = NO;
    s.bezelStyle = NSBezelStyleRegularSquare;
    [s setButtonType:NSButtonTypeMomentaryChange];
    memcpy(s->_rgb, rgb, 3);
    s.wheel = wheel;
    s.chosen = chosen;
    s.tag = tag;
    s.target = self;
    s.action = action;
    s.toolTip = name;
    s.focusRingType = NSFocusRingTypeDefault;
    s.accessibilityLabel = name;
    s.accessibilityRole = wheel ? NSAccessibilityButtonRole : NSAccessibilityRadioButtonRole;
    if (!wheel) s.accessibilityValue = @(chosen);
    return s;
}

- (NSButton *)symbol:(NSString *)name tip:(NSString *)tip action:(SEL)action tag:(NSInteger)tag {
    NSButton *b = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:name accessibilityDescription:tip]
                                     target:self action:action];
    b.bordered = NO;
    b.imagePosition = NSImageOnly;
    b.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:13 weight:NSFontWeightRegular];
    b.contentTintColor = NSColor.secondaryLabelColor;
    b.toolTip = tip;
    b.accessibilityLabel = tip;
    b.tag = tag;
    b.frame = NSMakeRect(0, 0, 24, 22);
    return b;
}

// Seven preset colours and the wheel, left to right from `x`.
- (CGFloat)addSwatches:(NSView *)row at:(CGFloat)x y:(CGFloat)y rgb:(const uint8_t *)rgb forEdit:(BOOL)edit {
    BOOL preset = isPreset(rgb);
    for (int i = 0; i < 7; i++) {
        FSMSwatch *s = [self swatch:kPresets[i] wheel:NO chosen:!memcmp(kPresets[i], rgb, 3)
                               name:[self t:FSMColourFirst + i] action:@selector(pick:) tag:(edit ? 100 : 0) + i];
        s.frame = NSMakeRect(x, y, 18, 18);
        [row addSubview:s];
        x += 22;
    }
    FSMSwatch *other = [self swatch:rgb wheel:YES chosen:!preset name:[self t:FSMCustom]
                             action:@selector(other:) tag:edit ? 100 : 0];
    other.frame = NSMakeRect(x, y, 18, 18);
    [row addSubview:other];
    return x + 18;
}

- (void)pick:(NSButton *)sender {
    BOOL edit = sender.tag >= 100;
    const uint8_t *c = kPresets[sender.tag % 100];
    if (edit) {
        memcpy(_editRGB, c, 3);
        [self commitEdit:YES];
    } else {
        memcpy(_newRGB, c, 3);
        self.focusTarget = @"new";
        [self rebuild];
    }
}

- (void)other:(NSButton *)sender {
    self.panelNew = sender.tag < 100;
    NSColorPanel *panel = NSColorPanel.sharedColorPanel;
    panel.showsAlpha = NO;
    panel.continuous = YES;
    panel.target = self;
    panel.action = @selector(colourChanged:);
    const uint8_t *c = self.panelNew ? _newRGB : _editRGB;
    panel.color = rgbColor(c);
    self.colourOpen = YES;
    [NSNotificationCenter.defaultCenter removeObserver:self name:NSWindowWillCloseNotification object:panel];
    [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(colourClosed:)
                                               name:NSWindowWillCloseNotification object:panel];
    [panel orderFront:nil];
}

- (void)colourChanged:(NSColorPanel *)panel {
    NSColor *c = [panel.color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    if (!c) return;
    uint8_t *to = self.panelNew ? _newRGB : _editRGB;
    to[0] = lround(c.redComponent * 255);
    to[1] = lround(c.greenComponent * 255);
    to[2] = lround(c.blueComponent * 255);
    // The wheel shows the pick while the panel is open.
    [self redrawWheels];
}

- (void)redrawWheels {
    forEachWheel(self.root, ^(FSMSwatch *s) {
        const uint8_t *c = s.tag < 100 ? self->_newRGB : self->_editRGB;
        memcpy(s->_rgb, c, 3);
        s.chosen = !isPreset(c);
        [s setNeedsDisplay:YES];
    });
}

- (void)colourClosed:(NSNotification *)note {
    [NSNotificationCenter.defaultCenter removeObserver:self name:NSWindowWillCloseNotification object:note.object];
    if (!self.colourOpen) return;
    self.colourOpen = NO;
    NSColorPanel.sharedColorPanel.target = nil;
    NSColorPanel.sharedColorPanel.action = NULL;
    if (!self.panelNew && self.editing) [self commitEdit:YES];
    else [self rebuild];
}

- (void)closeColourPanel {
    if (!self.colourOpen) return;
    self.colourOpen = NO;
    NSColorPanel *panel = NSColorPanel.sharedColorPanel;
    [NSNotificationCenter.defaultCenter removeObserver:self name:NSWindowWillCloseNotification object:panel];
    panel.target = nil;
    panel.action = NULL;
    [panel orderOut:nil];
}

- (NSString *)trimmed:(NSString *)s { return [s stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet]; }

- (void)create:(id)sender {
    NSString *name = [self trimmed:self.draftField.stringValue ?: self.draftName ?: @""];
    if (!name.length || self.full) return;
    [self send:1 a:name b:hexOf(_newRGB) c:nil];
    self.draftName = @"";
    self.draftField.stringValue = @"";
    self.createButton.enabled = NO;
}

- (void)commitEdit:(BOOL)keepOpen {
    if (!self.editing) return;
    NSString *typed = [self trimmed:self.editField ? self.editField.stringValue : self.editName ?: @""];
    NSString *original = nil;
    for (NSDictionary *l in self.labels)
        if ([l[@"id"] isEqual:self.editing]) original = l[@"name"];
    NSString *name = typed.length ? typed : original;
    if (!name) return;
    [self send:2 a:self.editing b:name c:hexOf(_editRGB)];
    self.editName = name;
    if (!keepOpen) {
        self.editing = nil;
        self.editField = nil;
    }
    self.focusTarget = keepOpen ? @"edit" : nil;
    [self rebuild];
}

- (void)startEdit:(NSButton *)sender {
    NSDictionary *l = self.labels[sender.tag];
    self.editing = l[@"id"];
    self.editName = l[@"name"];
    memcpy(_editRGB, [l[@"rgb"] bytes], 3);
    self.focusTarget = @"edit";
    [self rebuild];
}

- (void)remove:(NSButton *)sender {
    NSDictionary *l = self.labels[sender.tag];
    [self send:3 a:l[@"id"] b:nil c:nil];
}

- (void)close:(id)sender {
    [self closeColourPanel];
    [self send:4 a:nil b:nil c:nil];
}

- (void)cancelOperation:(id)sender {
    if (self.editing) {
        self.editing = nil;
        self.editField = nil;
        self.focusTarget = @"new";
        [self rebuild];
    } else {
        [self close:nil];
    }
}

// Return confirms, Escape backs out one level, a name stops at the limit.
- (BOOL)control:(NSControl *)control textView:(NSTextView *)tv doCommandBySelector:(SEL)command {
    if (command == @selector(cancelOperation:)) {
        [self cancelOperation:nil];
        return YES;
    }
    return NO;
}

- (void)controlTextDidChange:(NSNotification *)note {
    NSTextField *field = note.object;
    if (self.limit && field.stringValue.length > self.limit)
        field.stringValue = [field.stringValue substringToIndex:self.limit];
    if (field == self.draftField) {
        self.draftName = field.stringValue;
        self.createButton.enabled = [self trimmed:field.stringValue].length > 0;
    } else {
        self.editName = field.stringValue;
    }
}

- (void)fieldAction:(NSTextField *)field {
    if (field == self.draftField) [self create:nil];
    else [self commitEdit:NO];
}

- (FSMField *)field:(NSString *)value placeholder:(NSString *)hint {
    FSMField *field = [[FSMField alloc] initWithFrame:NSMakeRect(0, 0, 100, 24)];
    field.stringValue = value ?: @"";
    field.placeholderString = hint;
    field.bezelStyle = NSTextFieldRoundedBezel;
    field.font = [NSFont systemFontOfSize:13.5];
    field.delegate = self;
    field.target = self;
    field.action = @selector(fieldAction:);
    field.accessibilityLabel = hint.length ? hint : [self t:FSMRename];
    return field;
}

- (void)rebuild {
    CGFloat W = 460, inset = 22, cw = W - 2 * inset;
    // Laid out from the top, then mirrored into AppKit's origin.
    NSMutableArray<NSView *> *views = [NSMutableArray new];
    CGFloat y = 22;

    NSTextField *title = [NSTextField labelWithString:[self t:FSMTitle]];
    title.font = [NSFont systemFontOfSize:18 weight:NSFontWeightBold];
    title.frame = NSMakeRect(inset, y, cw, 24);
    title.accessibilityRole = NSAccessibilityStaticTextRole;
    [views addObject:title];
    y += 24 + 4;

    NSTextField *note = caption([self t:FSMNote], [NSFont systemFontOfSize:12.5], NSColor.secondaryLabelColor, cw);
    note.frame = NSMakeRect(inset, y, cw, NSHeight(note.frame));
    [views addObject:note];
    y += NSHeight(note.frame) + 14;

    self.draftField = nil;
    self.createButton = nil;
    if (self.full) {
        NSTextField *warn = caption([self t:FSMFull], [NSFont systemFontOfSize:12.5], NSColor.systemOrangeColor, cw);
        warn.frame = NSMakeRect(inset, y, cw, NSHeight(warn.frame));
        [views addObject:warn];
        y += NSHeight(warn.frame) + 4;
    } else {
        NSButton *create = [NSButton buttonWithTitle:[self t:FSMCreate] target:self action:@selector(create:)];
        create.bezelStyle = NSBezelStyleRounded;
        create.controlSize = NSControlSizeRegular;
        [create sizeToFit];
        CGFloat bw = NSWidth(create.frame);
        CGFloat swatchesWidth = 7 * 22 + 18;
        CGFloat fw = cw - swatchesWidth - bw - 20;
        FSMField *field = [self field:self.draftName placeholder:[self t:FSMPlaceholder]];
        field.frame = NSMakeRect(inset, y, fw, 24);
        [views addObject:field];
        self.draftField = field;
        NSView *swatches = [[NSView alloc] initWithFrame:NSMakeRect(inset + fw + 10, y, swatchesWidth, 24)];
        [self addSwatches:swatches at:0 y:3 rgb:_newRGB forEdit:NO];
        [views addObject:swatches];
        create.frame = NSMakeRect(inset + cw - bw, y - 1, bw, NSHeight(create.frame));
        create.enabled = [self trimmed:self.draftName ?: @""].length > 0;
        create.keyEquivalent = @"";
        [views addObject:create];
        self.createButton = create;
        y += 28;
    }
    y += 10;
    NSBox *rule = [[NSBox alloc] initWithFrame:NSMakeRect(inset, y, cw, 1)];
    rule.boxType = NSBoxSeparator;
    [views addObject:rule];
    y += 1 + 8;

    self.editField = nil;
    NSUInteger n = self.labels.count;
    CGFloat listH;
    if (!n) {
        NSTextField *empty = caption([self t:FSMEmpty], [NSFont systemFontOfSize:13], NSColor.secondaryLabelColor, cw);
        empty.frame = NSMakeRect(inset, y, cw, NSHeight(empty.frame));
        [views addObject:empty];
        listH = NSHeight(empty.frame);
    } else {
        CGFloat rowH = 36;
        listH = MIN(n * rowH, 7 * rowH);
        NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(inset - 6, y, cw + 12, listH)];
        scroll.drawsBackground = NO;
        scroll.hasVerticalScroller = n * rowH > listH;
        scroll.autohidesScrollers = YES;
        scroll.borderType = NSNoBorder;
        NSView *doc = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, cw + 12, n * rowH)];
        for (NSUInteger i = 0; i < n; i++) {
            NSDictionary *l = self.labels[i];
            CGFloat top = n * rowH - (i + 1) * rowH;  // the document is not flipped
            NSView *row = [[NSView alloc] initWithFrame:NSMakeRect(0, top, cw + 12, rowH)];
            const uint8_t *rgb = [l[@"rgb"] bytes];
            BOOL editing = [self.editing isEqual:l[@"id"]];
            if (editing) {
                NSTextField *field = [self field:self.editName placeholder:@""];
                field.frame = NSMakeRect(6, 6, 170, 24);
                field.accessibilityLabel = [self t:FSMRename];
                [row addSubview:field];
                self.editField = (FSMField *)field;
                [self addSwatches:row at:6 + 170 + 12 y:9 rgb:_editRGB forEdit:YES];
            } else {
                NSView *dot = [[NSView alloc] initWithFrame:NSMakeRect(6, (rowH - 12) / 2, 12, 12)];
                dot.wantsLayer = YES;
                dot.layer.cornerRadius = 6;
                dot.layer.backgroundColor = rgbColor(rgb).CGColor;
                [row addSubview:dot];
                NSTextField *name = [NSTextField labelWithString:l[@"name"]];
                name.font = [NSFont systemFontOfSize:13.5 weight:NSFontWeightMedium];
                name.lineBreakMode = NSLineBreakByTruncatingTail;
                name.frame = NSMakeRect(28, (rowH - 18) / 2, cw - 28 - 150, 18);
                [row addSubview:name];
                NSTextField *count = [NSTextField labelWithString:l[@"count"]];
                count.font = [NSFont systemFontOfSize:12];
                count.textColor = NSColor.secondaryLabelColor;
                count.alignment = NSTextAlignmentRight;
                count.frame = NSMakeRect(cw + 12 - 6 - 54 - 90, (rowH - 16) / 2, 90, 16);
                [row addSubview:count];
                NSButton *edit = [self symbol:@"pencil" tip:[self t:FSMRename] action:@selector(startEdit:) tag:i];
                edit.frame = NSMakeRect(cw + 12 - 6 - 54, (rowH - 22) / 2, 24, 22);
                [row addSubview:edit];
                NSButton *trash = [self symbol:@"trash" tip:[self t:FSMDelete] action:@selector(remove:) tag:i];
                trash.frame = NSMakeRect(cw + 12 - 6 - 28, (rowH - 22) / 2, 24, 22);
                [row addSubview:trash];
                row.accessibilityLabel = l[@"name"];
            }
            [doc addSubview:row];
        }
        scroll.documentView = doc;
        // The first row sits at the top of the scroll view.
        [doc scrollPoint:NSMakePoint(0, NSHeight(doc.frame))];
        [views addObject:scroll];
    }
    y += listH + 16;

    NSButton *close = [NSButton buttonWithTitle:[self t:FSMClose] target:self action:@selector(close:)];
    close.bezelStyle = NSBezelStyleRounded;
    [close sizeToFit];
    close.frame = NSMakeRect(inset + cw - NSWidth(close.frame), y, NSWidth(close.frame), NSHeight(close.frame));
    [views addObject:close];
    y += NSHeight(close.frame) + 18;

    // Mirror into AppKit's bottom-left origin.
    NSView *flip = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, W, y)];
    for (NSView *v in views) {
        NSRect f = v.frame;
        f.origin.y = y - NSMaxY(f);
        v.frame = f;
        [flip addSubview:v];
    }
    NSView *content = flip;
    self.root = content;

    NSView *backdrop = [self backdropFor:content];
    backdrop.frame = NSMakeRect(0, 0, W, y);
    [self.panel setContentSize:NSMakeSize(W, y)];
    self.panel.contentView = backdrop;
    content.frame = NSMakeRect(0, 0, W, y);
    [self restoreFocus];
}

- (void)restoreFocus {
    NSString *want = self.focusTarget;
    self.focusTarget = nil;
    NSTextField *target = [want isEqual:@"edit"] ? self.editField : [want isEqual:@"new"] ? self.draftField : nil;
    if (!target && !want && self.editField) target = self.editField;
    if (!target && !want) target = self.draftField;
    if (target) {
        [self.panel makeFirstResponder:target];
        NSText *editor = [self.panel fieldEditor:YES forObject:target];
        if (editor) editor.selectedRange = NSMakeRange(editor.string.length, 0);
    }
}

- (void)apply:(const FSMState *)state {
    NSMutableArray<NSString *> *text = [NSMutableArray new];
    for (int i = 0; i < FSMTextCount; i++) [text addObject:mstr(state->text[i])];
    NSMutableArray<NSDictionary *> *labels = [NSMutableArray new];
    for (size_t i = 0; i < state->count; i++) {
        const FSMLabel *l = &state->labels[i];
        [labels addObject:@{@"id": mstr(l->id), @"name": mstr(l->name), @"count": mstr(l->count),
                            @"rgb": [NSData dataWithBytes:l->rgb length:3]}];
    }
    BOOL first = !self.panel;
    self.text = text;
    self.limit = state->name_limit;
    if (first) {
        memcpy(_newRGB, state->new_rgb, 3);
        self.draftName = @"";
    }
    if (!first && state->signature == self.signature) return;
    self.signature = state->signature;
    self.labels = labels;
    self.full = state->full;
    if (self.editing) {
        BOOL still = NO;
        for (NSDictionary *l in labels)
            if ([l[@"id"] isEqual:self.editing]) still = YES;
        if (!still) { self.editing = nil; self.editField = nil; }
    }
    if (first) {
        NSPanel *panel = [[FSManagerSheet alloc] initWithContentRect:NSMakeRect(0, 0, 460, 300)
                                                           styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskFullSizeContentView
                                                             backing:NSBackingStoreBuffered defer:NO];
        panel.titleVisibility = NSWindowTitleHidden;
        panel.titlebarAppearsTransparent = YES;
        panel.releasedWhenClosed = NO;
        panel.delegate = self;
        panel.appearance = self.parent.contentView.effectiveAppearance;
        panel.accessibilityLabel = [self t:FSMTitle];
        panel.opaque = NO;
        panel.backgroundColor = NSColor.clearColor;
        self.panel = panel;
        self.focusTarget = @"new";
        [self rebuild];
        [self.parent beginSheet:panel completionHandler:nil];
        [self restoreFocus];
    } else {
        [self rebuild];
    }
}

- (void)dismiss {
    [self closeColourPanel];
    if (self.panel) {
        if (self.panel.sheetParent) [self.panel.sheetParent endSheet:self.panel];
        [self.panel orderOut:nil];
    }
    self.panel = nil;
    self.root = nil;
    self.editing = nil;
    self.draftField = self.editField = nil;
}

// A close by any other way (the window going away) reaches Rust once.
- (void)windowWillClose:(NSNotification *)note {
    if (self.panel && !self.closing) [self send:4 a:nil b:nil c:nil];
}
@end

// Shows or updates the sheet on the window of `host`. Returns whether it is up.
bool fs_label_manager(void *host, const FSMState *state, FSMNotify notify) {
    NSView *view = (__bridge NSView *)host;
    if (!view.window) return false;
    if (!manager) manager = [FSManager new];
    manager.notify = notify;
    if (!manager.panel) manager.parent = view.window;
    [manager apply:state];
    return manager.panel != nil;
}

void fs_label_manager_hide(void) {
    if (!manager || !manager.panel) return;
    manager.closing = YES;
    [manager dismiss];
    manager.closing = NO;
}

// For the demo's checks: what the sheet shows and does, driven with real
// controls. Step 1 types into the new-label field and presses Create, 2 picks
// a preset colour, 3 starts renaming the first label and commits a new name,
// 4 deletes the first label, 5 presses Close, 6 reports the layout.
bool fs_label_manager_probe(int step, char *out, size_t cap) {
    if (!manager || !manager.panel) { snprintf(out, cap, "no sheet"); return false; }
    FSManager *m = manager;
    switch (step) {
    case 1: {
        [m.panel makeFirstResponder:m.draftField];
        m.draftField.stringValue = @"Probe label";
        [m controlTextDidChange:[NSNotification notificationWithName:NSControlTextDidChangeNotification object:m.draftField]];
        snprintf(out, cap, "create enabled=%d", m.createButton.enabled);
        [m.createButton performClick:nil];
        return true;
    }
    case 2: {
        FSMSwatch *target = nil;
        for (NSView *v in m.root.subviews) for (NSView *s in v.subviews)
            if ([s isKindOfClass:FSMSwatch.class] && !((FSMSwatch *)s).wheel && ((FSMSwatch *)s).tag == 4) target = (FSMSwatch *)s;
        if (!target) { snprintf(out, cap, "no swatch"); return false; }
        [target performClick:nil];
        snprintf(out, cap, "picked blue, new=%s", hexOf(m->_newRGB).UTF8String);
        return true;
    }
    case 3: {
        NSButton *first = findButton(m.root, @selector(startEdit:), 0);
        if (!first) { snprintf(out, cap, "no edit button"); return false; }
        [first performClick:nil];
        BOOL focused = m.editField != nil && m.panel.firstResponder == [m.panel fieldEditor:NO forObject:m.editField];
        m.editField.stringValue = @"Renamed";
        [m controlTextDidChange:[NSNotification notificationWithName:NSControlTextDidChangeNotification object:m.editField]];
        [m fieldAction:m.editField];
        snprintf(out, cap, "editing field focused=%d", focused);
        return true;
    }
    case 4: {
        NSButton *found = findButton(m.root, @selector(remove:), 0);
        if (!found) { snprintf(out, cap, "no delete button"); return false; }
        [found performClick:nil];
        snprintf(out, cap, "delete pressed");
        return true;
    }
    case 5:
        [m cancelOperation:nil];
        snprintf(out, cap, "escape sent");
        return true;
    default: {
        NSRect f = m.panel.frame;
        NSRect p = m.parent.frame;
        snprintf(out, cap, "sheet %.0fx%.0f inside parent=%d key=%d sheet=%d labels=%lu limit=%u",
                 f.size.width, f.size.height, NSContainsRect(p, f), m.panel.isKeyWindow,
                 m.panel.sheetParent != nil, (unsigned long)m.labels.count, m.limit);
        return true;
    }
    }
}

// The sheet's pixels, premultiplied RGBA, for the demo's screenshots. The
// sheet is a window of its own, so it is drawn from its own view tree; the
// glass behind it is the compositor's and does not appear in this picture.
bool fs_label_manager_snapshot(uint8_t **rgba, int *width, int *height, int *x, int *y) {
    if (!manager || !manager.panel || !manager.parent) return false;
    NSView *view = manager.panel.contentView;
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
    CGFloat scale = manager.parent.backingScaleFactor;
    NSRect pf = manager.parent.frame, sf = manager.panel.frame;
    *x = (int)llround((NSMinX(sf) - NSMinX(pf)) * scale);
    *y = (int)llround((NSMaxY(pf) - NSMaxY(sf)) * scale);
    return true;
}

void fs_label_manager_free(uint8_t *rgba) { free(rgba); }
