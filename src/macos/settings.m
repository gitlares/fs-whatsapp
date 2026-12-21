#import <AppKit/AppKit.h>

#import <ImageIO/ImageIO.h>
#import <QuartzCore/QuartzCore.h>

// Native settings document. All borrowed input expires on return.
typedef struct {
    const uint8_t *ptr;
    size_t len;
} FSSStr;

enum { FSSSwitch, FSSPopup, FSSText, FSSButton, FSSStepper, FSSPicture, FSSMeter, FSSLogo };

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
    FSSStr title;
    uint64_t signature;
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
    case FSSPicture: case FSSLogo: return 52;
    case FSSMeter: return 160;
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
    case FSSPicture: case FSSLogo: return 52;
    case FSSMeter: return 14;
    case FSSSwitch: return fitted(FSSSwitch).height;
    case FSSStepper: return fitted(FSSStepper).height;
    case FSSPopup: return MAX(fitted(FSSPopup).height, 24);
    default: return MAX(fitted(c->kind).height, 24);
    }
}

typedef struct {
    CGFloat height, textW, clusterW, clusterH; BOOL stacked,below;
} FSSGeo;

static FSSGeo geometry(const FSSRow *row, CGFloat cardWidth) {
    FSSGeo g = {0};
    CGFloat inner = cardWidth - 2 * kCardPad;
    if (row->note) {
        g.textW = inner;
        g.height = MAX(textHeight(sstr(row->title), noteFont(), inner) + 2 * kRowPad, kMinRow - 8);
        return g;
    }
    CGFloat natural=0;
    for(size_t i=0;i<row->ctl_count;i++) natural+=ctlWidth(&row->ctls[i])+(i?kGap:0);
    BOOL blank=!row->title.len && !row->desc.len;
    g.stacked=row->vertical || (row->ctl_count>1 && natural>inner);
    for (size_t i = 0; i < row->ctl_count; i++) {
        CGFloat w = ctlWidth(&row->ctls[i]), h = ctlHeight(&row->ctls[i]);
        if (g.stacked) {
            g.clusterW = MAX(g.clusterW, w);
            g.clusterH += h + (i ? 6 : 0);
        } else {
            g.clusterW += w + (i ? kGap : 0);
            g.clusterH = MAX(g.clusterH, h);
        }
    }
    g.below=!blank && g.clusterW>inner-140;
    g.clusterW=MIN(g.clusterW,inner);
    g.textW = g.below ? inner : MAX(inner - g.clusterW - (g.clusterW > 0 ? 16 : 0), 120);
    NSString *title = sstr(row->title), *desc = sstr(row->desc);
    CGFloat text = textHeight(title, titleFont(), g.textW);
    if (desc.length) text += 2 + textHeight(desc, descFont(), g.textW);
    g.height = MAX(MAX(text + 2 * kRowPad, g.clusterH + 2 * kRowPad - 2), kMinRow);
    if (g.below) g.height=text + 2*kRowPad + 8 + g.clusterH;
    return g;
}

static NSImage *settingsThumbnail(NSString *path, NSInteger size) {
    if (!path.length) return nil;
    CGImageSourceRef source=CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path],NULL);
    if (!source) return nil;
    NSDictionary *options=@{(__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways:@YES,
        (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform:@YES,
        (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize:@(size)};
    CGImageRef image=CGImageSourceCreateThumbnailAtIndex(source,0,(__bridge CFDictionaryRef)options);
    CFRelease(source);
    if (!image) return nil;
    NSImage *result=[[NSImage alloc] initWithCGImage:image size:NSZeroSize];
    CGImageRelease(image);
    return result;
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
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,NSNumber *> *limits;
@property(nonatomic,strong) FSSFill *fill;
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
    NSInteger limit=[self.limits[@(f.tag)] integerValue];
    if (limit>0 && ![(NSTextView *)f.currentEditor hasMarkedText]) {
        NSString *text=f.stringValue;
        NSUInteger end=0;
        for (NSInteger i=0;i<limit && end<text.length;i++)
            end=NSMaxRange([text rangeOfComposedCharacterSequenceAtIndex:end]);
        if(end<text.length) f.stringValue=[text substringToIndex:end];
    }
    [self report:f kind:2 value:0 text:f.stringValue];
}
- (void)controlTextDidEndEditing:(NSNotification *)n {
    NSTextField *f = n.object;
    [self report:f kind:3 value:0 text:f.stringValue];
}

- (void)submitted:(NSTextField *)sender {
    [self report:sender kind:2 value:0 text:sender.stringValue];
    [self report:sender kind:4 value:0 text:nil];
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
    case FSSPicture:
    case FSSLogo:
    case FSSButton: {
        NSButton *b = [NSButton buttonWithTitle:@"" target:self action:@selector(pressed:)];
        b.bezelStyle = NSBezelStyleRounded;
        control = b;
        break;
    }
    case FSSMeter: {
        NSLevelIndicator *meter=[NSLevelIndicator new];
        meter.levelIndicatorStyle=NSLevelIndicatorStyleContinuousCapacity;
        meter.minValue=0; meter.maxValue=100; meter.editable=NO;
        control=meter;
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
        f.target=c->on?self:nil;
        f.action=c->on?@selector(submitted:):NULL;
        self.limits[@(f.tag)]=@(c->selected);
        // A new epoch sets the text even in a secure field, which Rust cannot
        // read back (a cleared code); otherwise what is being typed stays.
        BOOL reset = [self.epochs[key] unsignedIntValue] != c->epoch || !self.epochs[key];
        self.epochs[key] = @(c->epoch);
        BOOL typing = f.currentEditor != nil;
        if (reset ? YES : (!typing && !c->secure))
            if (![f.stringValue isEqualToString:sstr(c->text)]) f.stringValue = sstr(c->text);
        break;
    }
    case FSSMeter: control.integerValue=c->selected; break;
    case FSSPicture: case FSSLogo: {
        NSButton *button=(NSButton *)control;
        button.bordered=NO;
        button.imagePosition=NSImageOnly;
        button.imageScaling=NSImageScaleProportionallyUpOrDown;
        button.image=c->kind==FSSLogo ? NSApp.applicationIconImage : (settingsThumbnail(sstr(c->text),128) ?: [NSImage imageWithSystemSymbolName:@"person.crop.circle" accessibilityDescription:nil]);
        button.wantsLayer=YES;
        button.layer.cornerRadius=c->kind==FSSPicture?26:0;
        button.layer.masksToBounds=YES;
        button.enabled=c->kind==FSSPicture;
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
    for (NSView *v in old) if (![v isKindOfClass:NSControl.class] || ![self.controls.allValues containsObject:(NSControl *)v]) [v removeFromSuperview];
    self.limits=[NSMutableDictionary new];
    if (!self.fill) {
        self.fill = [FSSFill new];
        self.fill.wantsLayer = YES;
        self.fill.layer.cornerRadius = kRadius;
        self.fill.layer.cornerCurve = kCACornerCurveContinuous;
    }
    [self addSubview:self.fill positioned:NSWindowBelow relativeTo:nil];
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
        CGFloat top = g.below ? y+kRowPad : y + (g.height - block) / 2;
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
        CGFloat cy = g.below ? top+block+8 : y + (g.height - g.clusterH) / 2;
        for (size_t i = row->ctl_count; i-- > 0;) {
            const FSSCtl *c = &row->ctls[i];
            NSString *key = [NSString stringWithFormat:@"%zu:%zu:%d:%d:%@", r, i, c->kind,c->secure, sstr(c->access)];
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
            CGFloat w = MIN(ctlWidth(c),width-2*kCardPad), h = ctlHeight(c);
            CGFloat x, yy;
            if (g.stacked) {
                // Stacked from the top, each against the right edge.
                x = right - w;
                CGFloat above = 0;
                for (size_t k = 0; k < i; k++) above += ctlHeight(&row->ctls[k]) + 6;
                yy = cy + above;
            } else {
                x = right - w;
                yy = cy+(g.clusterH-h)/2;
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
            if (control.superview!=self) [self addSubview:control];
        }
        y += g.height;
    }
    for (NSString *key in self.controls.allKeys)
        if (![keep containsObject:key]) {
            [self.controls[key] removeFromSuperview];
            [self.controls removeObjectForKey:key];
            [self.epochs removeObjectForKey:key];
        }
    self.fill.frame = NSMakeRect(0, 0, width, y);
    [self.fill setNeedsDisplay:YES];
}

- (BOOL)kindOf:(NSControl *)control is:(uint8_t)kind {
    switch (kind) {
    case FSSSwitch: return [control isKindOfClass:NSSwitch.class];
    case FSSPopup: return [control isKindOfClass:NSPopUpButton.class];
    case FSSText: return [control isKindOfClass:NSTextField.class];
    case FSSMeter: return [control isKindOfClass:NSLevelIndicator.class];
    case FSSPicture: case FSSLogo:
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

@interface FSSDocument : NSView
@end
@implementation FSSDocument
- (BOOL)isFlipped {return YES;}
@end

static NSColor *pageColor(NSArray *color) {
    CGFloat a=[color[3] doubleValue];
    return [NSColor colorWithSRGBRed:[color[0] doubleValue]/MAX(1,a) green:[color[1] doubleValue]/MAX(1,a)
                               blue:[color[2] doubleValue]/MAX(1,a) alpha:a/255];
}

@interface FSSPreview : NSView
@property(nonatomic,strong) NSImage *picture;
@property(nonatomic,copy) NSString *path;
@property(nonatomic,copy) NSNumber *generation;
@property(nonatomic,strong) NSColor *background;
@property(nonatomic,strong) NSColor *ink;
@property(nonatomic,strong) NSImage *tile;
@property(nonatomic) BOOL doodles;
@end
@implementation FSSPreview
- (void)drawRect:(NSRect)dirty {
    [self.background setFill]; NSRectFill(dirty);
    if (self.picture) {
        NSSize size=self.picture.size;
        CGFloat scale=MAX(NSWidth(self.bounds)/MAX(1,size.width), NSHeight(self.bounds)/MAX(1,size.height));
        CGFloat w=size.width*scale,h=size.height*scale;
        [self.picture drawInRect:NSMakeRect(NSMidX(self.bounds)-w/2,NSMidY(self.bounds)-h/2,w,h)];
    } else if(self.doodles && self.tile) {
        CGImageRef mask=[self.tile CGImageForProposedRect:NULL context:nil hints:nil];
        if(!mask) return;
        CGContextRef context=NSGraphicsContext.currentContext.CGContext;
        for(CGFloat x=0;x<NSWidth(self.bounds);x+=470) for(CGFloat y=NSHeight(self.bounds)-470;y>-470;y-=470) {
            CGRect rect=CGRectMake(x,y,470,470);
            CGContextSaveGState(context);
            CGContextClipToMask(context,rect,mask);
            CGContextSetFillColorWithColor(context,self.ink.CGColor);
            CGContextFillRect(context,rect);
            CGContextRestoreGState(context);
        }
    }
}
@end

@interface FSSPage : FSSDocument <NSSearchFieldDelegate>
@property(nonatomic,strong) NSScrollView *scroll;
@property(nonatomic,strong) FSSDocument *doc;
@property(nonatomic,strong) NSSearchField *search;
@property(nonatomic,strong) NSButton *back;
@property(nonatomic,strong) NSTextField *title;
@property(nonatomic,strong) NSTextField *empty;
@property(nonatomic,strong) NSTextField *previewTitle;
@property(nonatomic,strong) FSSPreview *preview;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,NSTextField *> *headers;
@property(nonatomic,strong) NSMutableArray<NSButton *> *swatches;
@property(nonatomic,strong) NSDictionary *meta;
@property(nonatomic) CGFloat x;
@property(nonatomic) CGFloat y;
@property(nonatomic) CGFloat width;
@property(nonatomic) FSSNotify notify;
@end
@implementation FSSPage
- (void)goBack:(id)sender {self.notify(12,0,0,1,0,NULL,0);}
- (void)swatch:(NSButton *)sender {self.notify(12,2,0,1,sender.tag,NULL,0);}
- (void)controlTextDidChange:(NSNotification *)n {[self sendSearch];}
- (void)sendSearch {
    NSData *bytes=[self.search.stringValue dataUsingEncoding:NSUTF8StringEncoding];
    self.notify(12,1,0,2,0,bytes.bytes,bytes.length);
}
- (BOOL)control:(NSControl *)control textView:(NSTextView *)view doCommandBySelector:(SEL)command {
    if(command!=@selector(cancelOperation:)) return NO;
    if(self.search.stringValue.length) {self.search.stringValue=@"";[self sendSearch];}
    else [self goBack:nil];
    return YES;
}
@end
static FSSPage *page;

void fs_settings_remove(void *hostPtr) {
    (void)hostPtr;
    for(FSSClip *clip in clips().allValues) clip.card.notify=NULL;
    [clips() removeAllObjects];
    [page removeFromSuperview];
    page=nil;
}

static NSTextField *pageHeading(NSView *parent, CGFloat size) {
    NSTextField *label=[NSTextField labelWithString:@""];
    label.font=[NSFont boldSystemFontOfSize:size];
    label.lineBreakMode=NSLineBreakByTruncatingTail;
    [parent addSubview:label];
    return label;
}

void fs_settings_page(void *hostPtr,const double *rect,FSSStr data,FSSStr tile,FSSNotify notify) {
    NSView *host=(__bridge NSView *)hostPtr;
    NSDictionary *meta=[NSJSONSerialization JSONObjectWithData:[NSData dataWithBytesNoCopy:(void *)data.ptr length:data.len freeWhenDone:NO] options:0 error:NULL];
    NSDictionary *preview=meta[@"preview"];
    if (page && (page.superview!=host || ![page.meta[@"account"] isEqual:meta[@"account"]] ||
        (page.meta[@"preview"]!=nil)!=(preview!=nil))) fs_settings_remove(hostPtr);
    if(!page) {
        page=[FSSPage new];
        page.headers=[NSMutableDictionary new];
        page.swatches=[NSMutableArray new];
        page.scroll=[NSScrollView new];
        page.scroll.drawsBackground=NO;
        page.scroll.hasVerticalScroller=YES;
        page.scroll.autohidesScrollers=YES;
        page.doc=[FSSDocument new];
        page.scroll.documentView=page.doc;
        [page addSubview:page.scroll];
        page.back=[NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:@"chevron.left" accessibilityDescription:nil] target:page action:@selector(goBack:)];
        page.back.bordered=NO;
        [page.doc addSubview:page.back];
        page.title=pageHeading(page.doc,preview?18:24);
        page.empty=pageHeading(page.doc,14);
        page.search=[NSSearchField new];
        page.search.delegate=page;
        [page.doc addSubview:page.search];
        if(preview) {
            page.preview=[FSSPreview new];
            page.preview.tile=[[NSImage alloc] initWithData:[NSData dataWithBytes:tile.ptr length:tile.len]];
            [page addSubview:page.preview];
            page.previewTitle=pageHeading(page,18);
        }
        [host addSubview:page positioned:NSWindowAbove relativeTo:nil];
    }
    page.notify=notify;
    page.meta=meta;
    CGFloat scale=MAX(host.window.backingScaleFactor,1);
    NSRect area=NSMakeRect(rect[0]/scale,rect[1]/scale,rect[2]/scale,rect[3]/scale);
    if(!host.isFlipped) area.origin.y=NSHeight(host.bounds)-NSMaxY(area);
    page.frame=area;
    page.hidden=[meta[@"hidden"] boolValue];
    CGFloat width=NSWidth(area),height=NSHeight(area);
    CGFloat left=preview ? MIN(MAX(width*.42,220),MAX(width-120,width*.5)) : width;
    page.scroll.frame=NSMakeRect(0,0,left,height);
    CGFloat usable=page.scroll.contentSize.width;
    page.width=preview ? MAX(100,usable-24) : MIN(MAX(0,usable-32),MAX(160,[meta[@"width"] doubleValue]));
    page.x=(usable-page.width)/2;
    page.back.frame=NSMakeRect(page.x,20,32,32);
    page.back.accessibilityLabel=meta[@"back"];
    page.back.toolTip=meta[@"back"];
    page.title.stringValue=meta[@"title"];
    page.title.frame=NSMakeRect(page.x+36,20,MAX(0,page.width-36),32);
    page.search.hidden=preview!=nil;
    if(!preview) {
        page.search.frame=NSMakeRect(page.x,66,page.width,30);
        page.search.placeholderString=meta[@"hint"];
        page.search.accessibilityLabel=meta[@"hint"];
        if(![page.search.stringValue isEqual:meta[@"query"]]) page.search.stringValue=meta[@"query"];
    } else {
        page.previewTitle.stringValue=preview[@"title"];
        page.previewTitle.frame=NSMakeRect(left+12,16,MAX(0,width-left-24),26);
        page.preview.frame=NSMakeRect(left,52,width-left,MAX(0,height-52));
        NSString *path=[preview[@"image"] isKindOfClass:NSString.class]?preview[@"image"]:@"";
        if(![path isEqual:page.preview.path] || ![preview[@"generation"] isEqual:page.preview.generation]){
            page.preview.path=path;
            page.preview.generation=preview[@"generation"];
            page.preview.picture=nil;
        }
        page.preview.background=pageColor(preview[@"color"]);
        page.preview.ink=pageColor(preview[@"ink"]);
        page.preview.doodles=[preview[@"doodles"] boolValue];
        [page.preview setNeedsDisplay:YES];
    }
    page.y=preview?62:104;
    for(NSTextField *header in page.headers.allValues) header.hidden=YES;
}

void fs_settings_preview(const uint32_t *pixels, size_t width, size_t height) {
    if (!page.preview || page.preview.picture || !width || !height) return;
    NSBitmapImageRep *bitmap=[[NSBitmapImageRep alloc]
        initWithBitmapDataPlanes:NULL pixelsWide:width pixelsHigh:height bitsPerSample:8
        samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace
        bytesPerRow:width*4 bitsPerPixel:32];
    if (!bitmap.bitmapData) return;
    memcpy(bitmap.bitmapData,pixels,width*height*4);
    NSImage *image=[[NSImage alloc] initWithSize:NSMakeSize(width,height)];
    [image addRepresentation:bitmap];
    page.preview.picture=image;
}

bool fs_settings(void *hostPtr,int slot,const FSSFrame *f,FSSNotify notify) {
    (void)hostPtr;
    FSSClip *clip=clips()[@(slot)];
    if(!f) {
        clip.card.notify=NULL;
        [clip removeFromSuperview];
        [clips() removeObjectForKey:@(slot)];
        return false;
    }
    if(!clip) {
        clip=[FSSClip new];
        FSSCard *card=[FSSCard new];
        card.slot=slot;
        card.controls=[NSMutableDictionary new];
        card.epochs=[NSMutableDictionary new];
        clip.card=card;
        [clip addSubview:card];
        [page.doc addSubview:clip];
        clips()[@(slot)]=clip;
    }
    if(f->title.len) {
        NSTextField *header=page.headers[@(slot)];
        if(!header) {header=pageHeading(page.doc,18);page.headers[@(slot)]=header;}
        header.hidden=NO;
        header.stringValue=sstr(f->title);
        header.frame=NSMakeRect(page.x,page.y+12,page.width,24);
        page.y+=44;
    }
    clip.card.notify=notify;
    CGFloat width=page.width;
    if(clip.card.signature!=f->signature || fabs(clip.card.laidWidth-width)>.01) {
        clip.card.signature=f->signature;
        clip.card.laidWidth=width;
        CGFloat height=fs_settings_measure(f->rows,f->count,width);
        clip.card.frame=NSMakeRect(0,0,width,height);
        [clip.card rebuild:f width:width];
    }
    clip.frame=NSMakeRect(page.x,page.y,width,NSHeight(clip.card.frame));
    page.y+=NSHeight(clip.frame)+8;
    return true;
}

void fs_settings_finish(void) {
    if(page.preview.path.length && !page.preview.picture && [page.preview.generation isKindOfClass:NSNumber.class])
        page.preview.picture=settingsThumbnail(page.preview.path,1600);
    NSArray *colors=page.meta[@"preview"][@"colors"];
    NSInteger cols=MAX(1,(NSInteger)((page.width+8)/88));
    for(NSUInteger i=0;i<colors.count;i++){
        NSDictionary *item=colors[i];
        if(page.swatches.count<=i){
            NSButton *button=[NSButton buttonWithTitle:@"" target:page action:@selector(swatch:)];
            button.bordered=NO;button.wantsLayer=YES;button.tag=i;
            [page.doc addSubview:button];[page.swatches addObject:button];
        }
        NSButton *button=page.swatches[i];
        button.frame=NSMakeRect(page.x+(page.width-(cols*88-8))/2+(i%cols)*88,page.y+(i/cols)*88,80,80);
        button.layer.backgroundColor=pageColor(item[@"color"]).CGColor;
        button.layer.borderColor=NSColor.controlAccentColor.CGColor;
        button.layer.borderWidth=[item[@"selected"] boolValue]?3:0;
        button.title=[item[@"theme"] boolValue]?item[@"name"]:@"";
        button.toolTip=item[@"name"];button.accessibilityLabel=item[@"name"];
        button.accessibilityValue=item[@"selected"];
    }
    while(page.swatches.count>colors.count){[page.swatches.lastObject removeFromSuperview];[page.swatches removeLastObject];}
    page.y+=((colors.count+cols-1)/cols)*88;
    page.empty.hidden=clips().count>0;
    page.empty.stringValue=page.meta[@"empty"];
    page.empty.frame=NSMakeRect(page.x,page.y+20,page.width,24);
    page.doc.frame=NSMakeRect(0,0,page.scroll.contentSize.width,MAX(page.scroll.contentSize.height,page.y+48));
    if([page.meta[@"focus"] boolValue]) {
        [page.doc scrollPoint:NSZeroPoint];
        [page.window makeFirstResponder:page.search];
    }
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
    NSView *host = (__bridge NSView *)hostPtr;
    if (slot!=0 || !page || page.hidden || !host.window) return false;
    NSView *capture=page;
    CGFloat scale = host.window.backingScaleFactor;
    NSRect b = capture.bounds;
    NSBitmapImageRep *rep = [capture bitmapImageRepForCachingDisplayInRect:b];
    [capture cacheDisplayInRect:b toBitmapImageRep:rep];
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
    NSRect f = capture.frame;
    CGFloat top = host.isFlipped ? NSMinY(f) : NSHeight(host.bounds) - NSMaxY(f);
    *x = (int)llround(NSMinX(f) * scale);
    *y = (int)llround(top * scale);
    return true;
}

void fs_settings_free(uint8_t *rgba) { free(rgba); }
