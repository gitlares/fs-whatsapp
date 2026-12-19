#import <AppKit/AppKit.h>

// Settings sections as native macOS forms: inset grouped cards of rows, each a
// title and a description on the left and AppKit's own controls on the right
// (NSSwitch, NSPopUpButton, NSTextField, NSButton, NSStepper), as System
// Settings lays them out. Rust keeps every value and applies every change
// through the same actions the egui rows used; this file draws what it is told
// and reports what the person did. egui lays the page out and scrolls it: it
// reserves each card's rectangle (the height comes from `fs_settings_measure`)
// and tells this file where the card is and how much of it the scroll area
// shows, so a card is clipped to that and never draws over the page's top.
// The card's fill and lines are the system's own dynamic colours: no opacity or
// tint is chosen here. The C mirror of these structs lives in settings.rs.

typedef struct {
    const uint8_t *ptr;
    size_t len;
} FSSStr;

enum { FSSSwitch, FSSPopup, FSSText, FSSButton, FSSStepper };

typedef struct {
    uint8_t kind, on, enabled, secure;
    int32_t selected;
    uint32_t epoch;
    FSSStr text, hint, access;
    const FSSStr *items;
    size_t item_count;
    double width;
} FSSCtl;

typedef struct {
    FSSStr title, desc;
    uint8_t vertical, note;
    const FSSCtl *ctls;
    size_t ctl_count;
} FSSRow;

typedef struct {
    double rect[4];  // the card, in egui points, in the window
    double clip[4];  // what the scroll area shows of it
    uint64_t signature;
    double ppp;
    uint8_t hidden;
    const FSSRow *rows;
    size_t count;
} FSSFrame;

// kind: 0 a switch (value 0 or 1), 1 an item picked or a button pressed
// (value is the index), 2 text changed, 3 text finished.
typedef void (*FSSNotify)(int32_t slot, int32_t row, int32_t ctl, int32_t kind, int64_t value,
                          const uint8_t *text, size_t len);

static NSString *sstr(FSSStr s) {
    if (!s.ptr || !s.len) return @"";
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}

static const CGFloat kCardPad = 16, kRowPad = 12, kMinRow = 44, kGap = 8, kRadius = 12;

static NSFont *titleFont(void) { return [NSFont systemFontOfSize:13]; }
static NSFont *descFont(void) { return [NSFont systemFontOfSize:11]; }
static NSFont *noteFont(void) { return [NSFont systemFontOfSize:12]; }

static CGFloat textWidth(NSString *s, NSFont *font) {
    return ceil([s sizeWithAttributes:@{NSFontAttributeName: font}].width);
}

// The height a wrapping label of this font needs for `width`, as its own cell
// measures it, without the two points the cell keeps above and below.
static CGFloat textHeight(NSString *s, NSFont *font, CGFloat width) {
    if (!s.length) return 0;
    static NSTextFieldCell *cell;
    if (!cell) {
        cell = [[NSTextFieldCell alloc] initTextCell:@""];
        cell.wraps = YES;
        cell.lineBreakMode = NSLineBreakByWordWrapping;
    }
    cell.font = font;
    cell.stringValue = s;
    return ceil([cell cellSizeForBounds:NSMakeRect(0, 0, width + 4, 10000)].height) - 4;
}

// The size AppKit gives a control of this kind, read once from a real one.
static NSSize fitted(int kind) {
    static NSSize sizes[5];
    static BOOL known[5];
    if (!known[kind]) {
        NSControl *c = nil;
        switch (kind) {
        case FSSSwitch: c = [NSSwitch new]; break;
        case FSSStepper: c = [NSStepper new]; break;
        case FSSPopup: c = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, 100, 24) pullsDown:NO]; break;
        case FSSButton: c = [NSButton buttonWithTitle:@"Title" target:nil action:NULL]; break;
        default: c = [[NSTextField alloc] initWithFrame:NSMakeRect(0, 0, 100, 24)]; ((NSTextField *)c).bezelStyle = NSTextFieldRoundedBezel; break;
        }
        sizes[kind] = c.fittingSize;
        known[kind] = YES;
    }
    return sizes[kind];
}

static CGFloat ctlWidth(const FSSCtl *c) {
    switch (c->kind) {
    case FSSSwitch: return fitted(FSSSwitch).width;
    case FSSPopup: return c->width;
    case FSSText: return c->width;
    case FSSButton: return MAX(textWidth(sstr(c->text), [NSFont systemFontOfSize:13]) + 28, 60);
    case FSSStepper: return textWidth(sstr(c->text), [NSFont monospacedDigitSystemFontOfSize:13 weight:NSFontWeightRegular]) + 10 + fitted(FSSStepper).width;
    }
    return 0;
}

static CGFloat ctlHeight(const FSSCtl *c) {
    switch (c->kind) {
    case FSSSwitch: return fitted(FSSSwitch).height;
    case FSSStepper: return fitted(FSSStepper).height;
    case FSSPopup: return MAX(fitted(FSSPopup).height, 24);
    default: return MAX(fitted(c->kind).height, 24);
    }
}

typedef struct {
    CGFloat height, textW, clusterW, clusterH;
} FSSGeo;

static FSSGeo geometry(const FSSRow *row, CGFloat cardWidth) {
    FSSGeo g = {0};
    CGFloat inner = cardWidth - 2 * kCardPad;
    if (row->note) {
        g.textW = inner;
        g.height = MAX(textHeight(sstr(row->title), noteFont(), inner) + 2 * kRowPad, kMinRow - 8);
        return g;
    }
    for (size_t i = 0; i < row->ctl_count; i++) {
        CGFloat w = ctlWidth(&row->ctls[i]), h = ctlHeight(&row->ctls[i]);
        if (row->vertical) {
            g.clusterW = MAX(g.clusterW, w);
            g.clusterH += h + (i ? 6 : 0);
        } else {
            g.clusterW += w + (i ? kGap : 0);
            g.clusterH = MAX(g.clusterH, h);
        }
    }
    g.clusterW = MIN(g.clusterW, inner * 0.6);
    g.textW = MAX(inner - g.clusterW - (g.clusterW > 0 ? 16 : 0), 120);
    NSString *title = sstr(row->title), *desc = sstr(row->desc);
    CGFloat text = textHeight(title, titleFont(), g.textW);
    if (desc.length) text += 2 + textHeight(desc, descFont(), g.textW);
    g.height = MAX(MAX(text + 2 * kRowPad, g.clusterH + 2 * kRowPad - 2), kMinRow);
    return g;
}

double fs_settings_measure(const FSSRow *rows, size_t count, double width) {
    CGFloat h = 0;
    for (size_t i = 0; i < count; i++) h += geometry(&rows[i], width).height;
    return h;
}

// A card background or line: the system's dynamic colour, resolved for the
// view's own appearance.
@interface FSSFill : NSView
@property(nonatomic) BOOL line;
@end
@implementation FSSFill
- (BOOL)wantsUpdateLayer { return YES; }
- (BOOL)isFlipped { return YES; }
- (NSView *)hitTest:(NSPoint)p { return nil; }
- (void)updateLayer {
    [self.effectiveAppearance performAsCurrentDrawingAppearance:^{
        NSColor *c = self.line ? NSColor.separatorColor : NSColor.quaternarySystemFillColor;
        self.layer.backgroundColor = c.CGColor;
    }];
}
- (void)viewDidChangeEffectiveAppearance { [self setNeedsDisplay:YES]; }
@end

@interface FSSCard : NSView <NSTextFieldDelegate>
@property(nonatomic) FSSNotify notify;
@property(nonatomic) int32_t slot;
@property(nonatomic) uint64_t signature;
@property(nonatomic) CGFloat laidWidth;
@property(nonatomic, strong) NSMutableDictionary<NSString *, NSControl *> *controls;
@property(nonatomic, strong) NSMutableDictionary<NSString *, NSNumber *> *epochs;
@property(nonatomic, strong) FSSFill *fill;
@end

@implementation FSSCard
- (BOOL)isFlipped { return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }

- (void)report:(NSControl *)sender kind:(int)kind value:(int64_t)value text:(NSString *)text {
    if (!self.notify) return;
    NSData *d = [text ?: @"" dataUsingEncoding:NSUTF8StringEncoding];
    self.notify(self.slot, (int32_t)(sender.tag >> 8), (int32_t)(sender.tag & 0xff), kind, value, d.bytes, d.length);
}

- (void)toggled:(NSSwitch *)sender { [self report:sender kind:0 value:sender.state == NSControlStateValueOn text:nil]; }
- (void)picked:(NSPopUpButton *)sender { [self report:sender kind:1 value:sender.indexOfSelectedItem text:nil]; }
- (void)pressed:(NSButton *)sender { [self report:sender kind:1 value:0 text:nil]; }
- (void)stepped:(NSStepper *)sender {
    // The stepper only says which way: it goes back to its middle.
    int64_t up = sender.integerValue > 50;
    sender.integerValue = 50;
    [self report:sender kind:1 value:up text:nil];
}
- (void)controlTextDidChange:(NSNotification *)n {
    NSTextField *f = n.object;
    [self report:f kind:2 value:0 text:f.stringValue];
}
- (void)controlTextDidEndEditing:(NSNotification *)n {
    NSTextField *f = n.object;
    [self report:f kind:3 value:0 text:f.stringValue];
}

- (NSControl *)makeControl:(const FSSCtl *)c {
    NSControl *control = nil;
    switch (c->kind) {
    case FSSSwitch: {
        NSSwitch *s = [NSSwitch new];
        s.target = self;
        s.action = @selector(toggled:);
        control = s;
        break;
    }
    case FSSPopup: {
        NSPopUpButton *p = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, c->width, 24) pullsDown:NO];
        p.target = self;
        p.action = @selector(picked:);
        ((NSPopUpButtonCell *)p.cell).lineBreakMode = NSLineBreakByTruncatingTail;
        control = p;
        break;
    }
    case FSSText: {
        NSTextField *f = c->secure ? [[NSSecureTextField alloc] initWithFrame:NSMakeRect(0, 0, c->width, 24)]
                                   : [[NSTextField alloc] initWithFrame:NSMakeRect(0, 0, c->width, 24)];
        f.bezelStyle = NSTextFieldRoundedBezel;
        f.font = [NSFont systemFontOfSize:13];
        f.delegate = self;
        f.lineBreakMode = NSLineBreakByTruncatingTail;
        f.usesSingleLineMode = YES;
        control = f;
        break;
    }
    case FSSButton: {
        NSButton *b = [NSButton buttonWithTitle:@"" target:self action:@selector(pressed:)];
        b.bezelStyle = NSBezelStyleRounded;
        control = b;
        break;
    }
    case FSSStepper: {
        NSStepper *s = [NSStepper new];
        s.minValue = 0;
        s.maxValue = 100;
        s.increment = 1;
        s.integerValue = 50;
        s.valueWraps = NO;
        s.autorepeat = NO;
        s.target = self;
        s.action = @selector(stepped:);
        control = s;
        break;
    }
    }
    return control;
}

// Brings a control to what Rust says. A text field being typed in keeps its text.
- (void)update:(NSControl *)control with:(const FSSCtl *)c key:(NSString *)key {
    control.enabled = c->enabled;
    NSString *label = sstr(c->access);
    if (label.length) control.accessibilityLabel = label;
    switch (c->kind) {
    case FSSSwitch:
        ((NSSwitch *)control).state = c->on ? NSControlStateValueOn : NSControlStateValueOff;
        break;
    case FSSPopup: {
        NSPopUpButton *p = (NSPopUpButton *)control;
        NSMutableArray<NSString *> *titles = [NSMutableArray new];
        for (size_t i = 0; i < c->item_count; i++) [titles addObject:sstr(c->items[i])];
        if (![p.itemTitles isEqualToArray:titles]) {
            [p removeAllItems];
            // Added to the menu itself, so equal titles stay apart.
            p.autoenablesItems = NO;
            for (NSString *t in titles) [p.menu addItemWithTitle:t action:nil keyEquivalent:@""];
        }
        if (c->selected >= 0 && c->selected < (int)titles.count && p.indexOfSelectedItem != c->selected)
            [p selectItemAtIndex:c->selected];
        break;
    }
    case FSSText: {
        NSTextField *f = (NSTextField *)control;
        f.placeholderString = sstr(c->hint);
        // A new epoch sets the text even in a secure field, which Rust cannot
        // read back (a cleared code); otherwise what is being typed stays.
        BOOL reset = [self.epochs[key] unsignedIntValue] != c->epoch || !self.epochs[key];
        self.epochs[key] = @(c->epoch);
        BOOL typing = f.currentEditor != nil;
        if (reset ? YES : (!typing && !c->secure))
            if (![f.stringValue isEqualToString:sstr(c->text)]) f.stringValue = sstr(c->text);
        break;
    }
    case FSSButton:
        ((NSButton *)control).title = sstr(c->text);
        break;
    case FSSStepper:
        break;
    }
}

- (NSTextField *)label:(NSString *)s font:(NSFont *)font colour:(NSColor *)colour frame:(NSRect)frame {
    NSTextField *l = [NSTextField wrappingLabelWithString:s];
    l.font = font;
    l.textColor = colour;
    l.selectable = NO;
    l.maximumNumberOfLines = 0;
    l.usesSingleLineMode = NO;
    l.lineBreakMode = NSLineBreakByWordWrapping;
    ((NSTextFieldCell *)l.cell).wraps = YES;
    // The cell keeps two points at each side: widen it so the text wraps as measured.
    frame.origin.x -= 2;
    frame.size.width += 4;
    frame.origin.y -= 2;
    frame.size.height += 4;
    l.frame = frame;
    return l;
}

- (void)rebuild:(const FSSFrame *)f width:(CGFloat)width {
    NSMutableSet<NSString *> *keep = [NSMutableSet new];
    NSMutableArray<NSView *> *old = [self.subviews mutableCopy];
    for (NSView *v in old) [v removeFromSuperview];
    if (!self.fill) {
        self.fill = [FSSFill new];
        self.fill.wantsLayer = YES;
        self.fill.layer.cornerRadius = kRadius;
        self.fill.layer.cornerCurve = kCACornerCurveContinuous;
    }
    [self addSubview:self.fill];
    CGFloat y = 0;
    for (size_t r = 0; r < f->count; r++) {
        const FSSRow *row = &f->rows[r];
        FSSGeo g = geometry(row, width);
        if (r) {
            FSSFill *line = [FSSFill new];
            line.line = YES;
            line.wantsLayer = YES;
            line.frame = NSMakeRect(kCardPad, y, width - kCardPad, 1.0 / MAX(self.window.backingScaleFactor, 1));
            [self addSubview:line];
        }
        if (row->note) {
            NSTextField *note = [self label:sstr(row->title) font:noteFont() colour:NSColor.secondaryLabelColor
                                      frame:NSMakeRect(kCardPad, y + kRowPad, g.textW, g.height - 2 * kRowPad)];
            [self addSubview:note];
            y += g.height;
            continue;
        }
        NSString *title = sstr(row->title), *desc = sstr(row->desc);
        CGFloat th = textHeight(title, titleFont(), g.textW), dh = desc.length ? textHeight(desc, descFont(), g.textW) : 0;
        CGFloat block = th + (dh ? 2 + dh : 0);
        CGFloat top = y + (g.height - block) / 2;
        NSTextField *t = [self label:title font:titleFont() colour:NSColor.labelColor
                               frame:NSMakeRect(kCardPad, top, g.textW, th)];
        t.accessibilityElement = NO;
        [self addSubview:t];
        if (dh) {
            NSTextField *d = [self label:desc font:descFont() colour:NSColor.secondaryLabelColor
                                   frame:NSMakeRect(kCardPad, top + th + 2, g.textW, dh)];
            d.accessibilityElement = NO;
            [self addSubview:d];
        }
        CGFloat right = width - kCardPad;
        CGFloat cy = y + (g.height - g.clusterH) / 2;
        for (size_t i = row->ctl_count; i-- > 0;) {
            const FSSCtl *c = &row->ctls[i];
            NSString *key = [NSString stringWithFormat:@"%zu:%zu", r, i];
            [keep addObject:key];
            NSControl *control = self.controls[key];
            if (!control || ![self kindOf:control is:c->kind]) {
                control = [self makeControl:c];
                self.controls[key] = control;
            }
            control.tag = ((NSInteger)r << 8) | (NSInteger)i;
            [self update:control with:c key:key];
            if (!control.accessibilityLabel.length) control.accessibilityLabel = title;
            if (desc.length) control.accessibilityHelp = desc;
            CGFloat w = ctlWidth(c), h = ctlHeight(c);
            CGFloat x, yy;
            if (row->vertical) {
                // Stacked from the top, each against the right edge.
                x = right - w;
                CGFloat above = 0;
                for (size_t k = 0; k < i; k++) above += ctlHeight(&row->ctls[k]) + 6;
                yy = cy + above;
            } else {
                x = right - w;
                yy = y + (g.height - h) / 2;
                right -= w + kGap;
            }
            control.frame = NSMakeRect(x, yy, w, h);
            if (c->kind == FSSStepper) {
                // The value reads to the left of the arrows.
                NSTextField *value = [NSTextField labelWithString:sstr(c->text)];
                value.font = [NSFont monospacedDigitSystemFontOfSize:13 weight:NSFontWeightRegular];
                value.alignment = NSTextAlignmentRight;
                value.accessibilityElement = NO;
                CGFloat arrows = fitted(FSSStepper).width;
                value.frame = NSMakeRect(x, yy + (h - 18) / 2, w - arrows - 10, 18);
                control.frame = NSMakeRect(x + w - arrows, yy, arrows, h);
                [self addSubview:value];
            }
            [self addSubview:control];
        }
        y += g.height;
    }
    for (NSString *key in self.controls.allKeys)
        if (![keep containsObject:key]) [self.controls removeObjectForKey:key];
    self.fill.frame = NSMakeRect(0, 0, width, y);
    [self.fill setNeedsDisplay:YES];
}

- (BOOL)kindOf:(NSControl *)control is:(uint8_t)kind {
    switch (kind) {
    case FSSSwitch: return [control isKindOfClass:NSSwitch.class];
    case FSSPopup: return [control isKindOfClass:NSPopUpButton.class];
    case FSSText: return [control isKindOfClass:NSTextField.class];
    case FSSButton: return [control isKindOfClass:NSButton.class] && ![control isKindOfClass:NSPopUpButton.class] && ![control isKindOfClass:NSSwitch.class];
    case FSSStepper: return [control isKindOfClass:NSStepper.class];
    }
    return NO;
}
@end

// The window clips a card to what the scroll area shows.
@interface FSSClip : NSView
@property(nonatomic, strong) FSSCard *card;
@end
@implementation FSSClip
- (BOOL)isFlipped { return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
@end

static NSMutableDictionary<NSNumber *, FSSClip *> *clips(void) {
    static NSMutableDictionary *d;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ d = [NSMutableDictionary new]; });
    return d;
}

// Shows, moves or hides slot's card. A null frame hides it.
bool fs_settings(void *hostPtr, int slot, const FSSFrame *f, FSSNotify notify) {
    NSView *host = (__bridge NSView *)hostPtr;
    FSSClip *clip = clips()[@(slot)];
    if (!f || f->hidden) {
        clip.hidden = YES;
        return clip != nil;
    }
    if (!host.window) return false;
    if (!clip) {
        clip = [[FSSClip alloc] initWithFrame:NSZeroRect];
        clip.wantsLayer = YES;
        clip.layer.masksToBounds = YES;
        FSSCard *card = [[FSSCard alloc] initWithFrame:NSZeroRect];
        card.slot = slot;
        card.controls = [NSMutableDictionary new];
        card.epochs = [NSMutableDictionary new];
        clip.card = card;
        [clip addSubview:card];
        [host addSubview:clip positioned:NSWindowAbove relativeTo:nil];
        clips()[@(slot)] = clip;
    }
    clip.card.notify = notify;
    // Everything here is in AppKit's points: egui's, times the zoom they carry.
    CGFloat scale = f->ppp / host.window.backingScaleFactor;
    double r[4], c[4];
    for (int i = 0; i < 4; i++) {
        r[i] = f->rect[i] * scale;
        c[i] = f->clip[i] * scale;
    }
    CGFloat x0 = MAX(r[0], c[0]), y0 = MAX(r[1], c[1]);
    CGFloat x1 = MIN(r[0] + r[2], c[0] + c[2]), y1 = MIN(r[1] + r[3], c[1] + c[3]);
    if (x1 <= x0 || y1 <= y0) {
        clip.hidden = YES;
        return true;
    }
    NSRect visible = NSMakeRect(x0, y0, x1 - x0, y1 - y0);
    if (!host.isFlipped) visible.origin.y = NSHeight(host.bounds) - NSMaxY(visible);
    if (!NSEqualRects(clip.frame, visible)) clip.frame = visible;
    clip.hidden = NO;
    NSRect inside = NSMakeRect(r[0] - x0, r[1] - y0, r[2], r[3]);
    if (!NSEqualRects(clip.card.frame, inside)) clip.card.frame = inside;
    if (clip.card.signature != f->signature || fabs(clip.card.laidWidth - r[2]) > 0.01) {
        clip.card.signature = f->signature;
        clip.card.laidWidth = r[2];
        [clip.card rebuild:f width:r[2]];
    }
    return true;
}

void fs_settings_remove(void *hostPtr) {
    (void)hostPtr;
    for (FSSClip *clip in clips().allValues) [clip removeFromSuperview];
    [clips() removeAllObjects];
}

// For the demo's checks: what is on screen, and the controls driven with real
// events. step 1 reports the cards, 2 flips the first switch, 3 picks the
// second item of the first popup, 4 types in the first text field.
bool fs_settings_probe(int step, char *out, size_t cap) {
    NSMutableArray<NSControl *> *all = [NSMutableArray new];
    NSMutableString *cards = [NSMutableString new];
    for (NSNumber *slot in [clips().allKeys sortedArrayUsingSelector:@selector(compare:)]) {
        FSSClip *clip = clips()[slot];
        if (clip.hidden) continue;
        [cards appendFormat:@"[%@ %.0fx%.0f at %.0f,%.0f]", slot, NSWidth(clip.card.frame), NSHeight(clip.card.frame),
                            NSMinX(clip.frame), NSMinY(clip.frame)];
        NSArray *keys = [clip.card.controls.allKeys sortedArrayUsingComparator:^NSComparisonResult(NSString *a, NSString *b) {
            return [a compare:b options:NSNumericSearch];
        }];
        for (NSString *k in keys) [all addObject:clip.card.controls[k]];
    }
    switch (step) {
    case 2:
        for (NSControl *c in all)
            if ([c isKindOfClass:NSSwitch.class]) {
                [(NSSwitch *)c performClick:nil];
                snprintf(out, cap, "switch now %ld", (long)((NSSwitch *)c).state);
                return true;
            }
        break;
    case 3:
        for (NSControl *c in all)
            if ([c isKindOfClass:NSPopUpButton.class] && ((NSPopUpButton *)c).numberOfItems > 1) {
                NSPopUpButton *p = (NSPopUpButton *)c;
                [p selectItemAtIndex:1];
                [p sendAction:p.action to:p.target];
                snprintf(out, cap, "popup picked %s", p.titleOfSelectedItem.UTF8String);
                return true;
            }
        break;
    case 4:
        for (NSControl *c in all)
            if ([c isKindOfClass:NSTextField.class] && ((NSTextField *)c).isEditable && c.window) {
                NSTextField *f = (NSTextField *)c;
                [f.window makeFirstResponder:f];
                f.currentEditor.string = @"socks5h://127.0.0.1:9050";
                [NSNotificationCenter.defaultCenter postNotificationName:NSControlTextDidChangeNotification object:f];
                snprintf(out, cap, "typed in field with %zu chars", f.stringValue.length);
                return true;
            }
        break;
    case 5: {
        FSSClip *clip = clips()[@0];
        NSMutableString *report = [NSMutableString new];
        for (NSView *v in clip.card.subviews)
            if ([v isKindOfClass:NSTextField.class] && !((NSTextField *)v).isEditable && !((NSTextField *)v).isBezeled) {
                NSTextField *t = (NSTextField *)v;
                if ([t.stringValue hasPrefix:@"System is"])
                    [report appendFormat:@"[%.0fx%.0f font %.1f lines %ld fit %.0f]", NSWidth(t.frame), NSHeight(t.frame),
                                         t.font.pointSize, (long)t.maximumNumberOfLines, [t.cell cellSizeForBounds:NSMakeRect(0, 0, NSWidth(t.frame), 1000)].height];
            }
        snprintf(out, cap, "%s", report.UTF8String);
        return true;
    }
    default:
        snprintf(out, cap, "%lu controls %s", (unsigned long)all.count, cards.UTF8String);
        return true;
    }
    snprintf(out, cap, "no control for step %d", step);
    return false;
}

// One card's pixels, premultiplied RGBA, for the demo's screenshots.
bool fs_settings_snapshot(int slot, uint8_t **rgba, int *width, int *height, int *x, int *y, void *hostPtr) {
    FSSClip *clip = clips()[@(slot)];
    NSView *host = (__bridge NSView *)hostPtr;
    if (!clip || clip.hidden || !host.window) return false;
    CGFloat scale = host.window.backingScaleFactor;
    NSRect b = clip.bounds;
    NSBitmapImageRep *rep = [clip bitmapImageRepForCachingDisplayInRect:b];
    [clip cacheDisplayInRect:b toBitmapImageRep:rep];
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
    NSRect f = clip.frame;
    CGFloat top = host.isFlipped ? NSMinY(f) : NSHeight(host.bounds) - NSMaxY(f);
    *x = (int)llround(NSMinX(f) * scale);
    *y = (int)llround(top * scale);
    return true;
}

void fs_settings_free(uint8_t *rgba) { free(rgba); }
