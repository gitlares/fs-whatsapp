#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#include "chat_list.h"

// The emoji picker's panel above the composer: the system's Liquid Glass
// (NSGlassEffectView on macOS 26, a popover material before it) holding a search
// field, a grid of emoji rows in an NSTableView whose row views are reused, the
// category bar and the Emoji, GIF and Stickers switch. Rust owns the rows, the
// selection, the recent emoji and every action; this file draws what it is
// handed and reports picks, typing, keys and clicks. Emoji are drawn by the
// system's font (Apple Color Emoji). The GIF and sticker grid recycles
// visible buttons and renders the current decoded frame for each.

static const CGFloat kMargin = 10, kSearchHeight = 34, kGap = 6, kRow = 40, kScrollbar = 6, kSwitchHeight = 28;

typedef struct {
    uint8_t header;
    FSStr text; // a heading, or the row's emoji joined by U+001F
    int64_t first;
} FSEmojiRow;

typedef struct {
    FSStr glyph, tip, key;
} FSEmojiCat;

typedef struct {size_t index; const uint32_t *pixels; size_t w,h;} FSPickerTile;
typedef struct {
    double x, y, w, h, ppp;
    uint8_t hidden, focus, set_offset;
    double offset;
    const FSEmojiRow *rows;
    size_t row_count;
    int64_t selected;
    FSStr query, hint, label;
    const FSEmojiCat *cats;
    size_t cat_count;
    int64_t cat_current;
    FSStr tabs[3];
    int64_t tab;
    uint8_t text[4], secondary[4], accent[4];
    size_t columns;
    uint8_t reaction;
    FSStr title, summary, close;
    FSStr media;
    const FSPickerTile *images;
    size_t count;
    uint8_t reset;
} FSEmojiFrame;

typedef struct {
    double offset;
    uint8_t exists, searching;
    size_t first,end,hover;
} FSEmojiState;

// kind: 1 pick (text; a: its place in the grid), 2 query (text), 3 key (a: 1 up, 2 down, 3 left, 4 right,
// 5 enter, 6 escape), 4 jump to a category (text: its label), 5 tab (a: index),
// 6 search focus gained, 7 search focus lost.
typedef void (*FSEmojiEvent)(int kind, const uint8_t *text, size_t len, double a);

static NSString *str(FSStr s) {
    if (!s.ptr || !s.len) return @"";
    return [[NSString alloc] initWithBytes:s.ptr length:s.len encoding:NSUTF8StringEncoding] ?: @"";
}

static NSColor *col(const uint8_t *c) {
    return [NSColor colorWithSRGBRed:c[0] / 255.0 green:c[1] / 255.0 blue:c[2] / 255.0 alpha:c[3] / 255.0];
}

@class FSPickerMedia;
@class FSEmojiController;

@interface FSEmojiItem : NSObject
@property(nonatomic) BOOL header;
@property(nonatomic, copy) NSString *text;
@property(nonatomic, copy) NSArray<NSString *> *emoji;
@property(nonatomic) NSInteger first;
@end
@implementation FSEmojiItem
@end

// ---------------------------------------------------------------------------
// The search field

@interface FSEmojiSearch : NSSearchField <NSSearchFieldDelegate>
@property(nonatomic, weak) FSEmojiController *owner;
@property(nonatomic) BOOL programmatic;
@end

// ---------------------------------------------------------------------------
// Row views

@interface FSEmojiRowView : NSView
@property(nonatomic, strong) FSEmojiItem *item;
@property(nonatomic, weak) FSEmojiController *owner;
@property(nonatomic) NSInteger hovered; // column under the pointer, or -1
@property(nonatomic) NSInteger selected; // column the keyboard is on, or -1
@property(nonatomic, copy) NSString *pressed; // emoji the button went down on
- (void)refresh;
@end

@interface FSEmojiCategories : NSView
@property(nonatomic, weak) FSEmojiController *owner;
@property(nonatomic, copy) NSArray<NSString *> *glyphs, *tips, *labels;
@property(nonatomic) NSInteger current, hovered;
@end

@interface FSEmojiController : NSObject <NSTableViewDataSource, NSTableViewDelegate>
@property(nonatomic, strong) NSView *root, *body;
@property(nonatomic, strong) FSEmojiSearch *search;
@property(nonatomic, strong) NSScrollView *scroll;
@property(nonatomic, strong) FSPickerMedia *media;
@property(nonatomic, strong) NSTableView *table;
@property(nonatomic, strong) FSEmojiCategories *categories;
@property(nonatomic, strong) NSSegmentedControl *tabs;
@property(nonatomic, strong) NSTextField *title, *summary;
@property(nonatomic, strong) NSButton *dismiss;
@property(nonatomic) NSInteger columns;
@property(nonatomic, copy) NSArray<FSEmojiItem *> *items;
@property(nonatomic) NSInteger selected;
@property(nonatomic) CGFloat scale;
@property(nonatomic) FSEmojiEvent notify;
@property(nonatomic, weak) NSView *host;
@property(nonatomic, strong) NSColor *ink, *secondary, *accent;
@property(nonatomic) NSUInteger signature;
@property(nonatomic) BOOL building;
- (void)emit:(int)kind text:(NSString *)text a:(double)a;
@end

@interface FSPickerCanvas : NSView
@end
@implementation FSPickerCanvas
- (BOOL)isFlipped { return YES; }
@end

@interface FSPickerMedia : NSScrollView <NSTextFieldDelegate>
@property(nonatomic,weak) FSEmojiController *owner;
@property(nonatomic,strong) FSPickerCanvas *canvas;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,NSButton *> *tiles;
@property(nonatomic,strong) NSDictionary *spec;
@property(nonatomic) CGFloat start,side;
@property(nonatomic) NSInteger mode;
@property(nonatomic) NSInteger hovered;
@end

@implementation FSPickerMedia
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self=[super initWithFrame:frame])) {
        self.drawsBackground=NO;
        self.hasVerticalScroller=YES;
        self.autohidesScrollers=YES;
        self.canvas=[FSPickerCanvas new];
        self.documentView=self.canvas;
        self.tiles=[NSMutableDictionary new];
        self.contentView.postsBoundsChangedNotifications=YES;
        [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(scrolled:)
            name:NSViewBoundsDidChangeNotification object:self.contentView];
        [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect options:NSTrackingMouseMoved|NSTrackingMouseEnteredAndExited|NSTrackingInVisibleRect|NSTrackingActiveInKeyWindow owner:self userInfo:nil]];
    }
    return self;
}
- (void)scrolled:(NSNotification *)n { [self.owner emit:27 text:nil a:0]; }
- (void)mouseMoved:(NSEvent *)event {
    NSPoint p=[self.canvas convertPoint:event.locationInWindow fromView:nil];
    NSInteger hit=0;
    for (NSButton *b in self.tiles.allValues) if (NSPointInRect(p,b.frame)) hit=b.tag+1;
    if (hit!=self.hovered) { self.hovered=hit; [self.owner emit:27 text:nil a:0]; }
}
- (void)mouseExited:(NSEvent *)e { self.hovered=0; [self.owner emit:27 text:nil a:0]; }
- (void)controlTextDidChange:(NSNotification *)n {
    NSTextField *field=n.object;
    if(field.tag!=10) [self.owner emit:(int)field.tag text:field.stringValue a:0];
}
- (void)fieldDone:(NSTextField *)field {
    [self.owner emit:field.tag==10?13:field.tag==11?19:16 text:field.stringValue a:0];
}
- (void)tap:(NSButton *)b {
    [self.owner emit:(int)b.tag text:nil a:0];
}
- (void)choose:(NSButton *)b { [self.owner emit:8 text:nil a:b.tag]; }
- (void)shelf:(NSButton *)b { [self.owner emit:9 text:nil a:b.tag]; }
- (void)menuItem:(NSMenuItem *)item {
    NSArray *args=item.representedObject;
    [self.owner emit:(int)item.tag text:args.lastObject a:[args.firstObject doubleValue]];
}
- (NSButton *)button:(NSString *)name code:(NSInteger)code rect:(NSRect)rect {
    NSButton *b=[NSButton buttonWithTitle:name target:self action:@selector(tap:)];
    b.tag=code;
    b.frame=rect;
    b.controlSize=NSControlSizeSmall;
    [self.canvas addSubview:b];
    return b;
}
- (void)field:(NSString *)hint value:(NSString *)value tag:(NSInteger)tag rect:(NSRect)rect {
    NSTextField *t=tag==10?[NSSecureTextField new]:[NSTextField new];
    t.frame=rect; t.placeholderString=hint;t.stringValue=value;
    t.tag=tag;t.target=self;t.delegate=self;t.action=@selector(fieldDone:);
    t.bezelStyle=NSTextFieldRoundedBezel;
    [self.canvas addSubview:t];
}
- (void)label:(NSString *)name rect:(NSRect)rect {
    NSTextField *t=[NSTextField wrappingLabelWithString:name];
    t.frame=rect; t.font=[NSFont systemFontOfSize:12];
    [self.canvas addSubview:t];
}
- (void)build:(NSDictionary *)spec {
    self.canvas.subviews=@[];
    [self.tiles removeAllObjects];
    CGFloat w=self.contentSize.width;
    CGFloat y=0;
    NSArray *actions=spec[@"actions"];
    NSArray *shelves=spec[@"shelves"];
    if (shelves.count) {
        NSScrollView *bar=[[NSScrollView alloc] initWithFrame:NSMakeRect(0,0,w,38)];
        bar.drawsBackground=NO;
        NSView *strip=[[NSView alloc] initWithFrame:NSMakeRect(0,0,shelves.count*36,36)];
        bar.documentView=strip;
        [self.canvas addSubview:bar];
        NSArray *icons=@[@"clock",@"star",@"message"];
        for (NSUInteger i=0;i<shelves.count;i++){
            NSString *symbol=i<3?icons[i]:i+1==shelves.count?@"plus":@"face.smiling";
            NSImage *icon=[NSImage imageWithSystemSymbolName:symbol accessibilityDescription:shelves[i]];
            NSButton *b=[NSButton buttonWithImage:icon target:self action:@selector(shelf:)];
            b.frame=NSMakeRect(i*36,0,34,34); b.toolTip=shelves[i]; b.tag=i;
            [b setAccessibilityLabel:shelves[i]];
            b.bordered=NO;
            if ([spec[@"selected"] isEqual:@(i)]) {
                b.contentTintColor=self.owner.accent;
                b.wantsLayer=YES; b.layer.cornerRadius=7;
                b.layer.backgroundColor=[self.owner.accent colorWithAlphaComponent:0.2].CGColor;
                [strip scrollRectToVisible:b.frame];
            }
            [strip addSubview:b];
        }
        y+=40;
    }
    if ([spec[@"key"] boolValue]){
        [self label:@"GIF search needs a valid GIPHY API key." rect:NSMakeRect(0,y,w,22)];
        [self field:@"GIPHY API key" value:@"" tag:10 rect:NSMakeRect(0,y+24,w-160,24)];
        [self button:@"developers.giphy.com" code:14 rect:NSMakeRect(w-152,y+24,152,24)];
        y+=54;
    }
    if ([spec[@"add"] boolValue]) {
        NSArray *f=spec[@"form"];
        [self label:f[0] rect:NSMakeRect(0,y,w,20)];
        [self field:f[1] value:f[8] tag:12 rect:NSMakeRect(0,y+22,w-200,25)];
        [self button:f[2] code:17 rect:NSMakeRect(w-196,y+22,96,25)];
        [self button:f[3] code:18 rect:NSMakeRect(w-98,y+22,96,25)];
        [self label:f[4] rect:NSMakeRect(0,y+60,w,20)];
        [self field:f[5] value:f[9] tag:11 rect:NSMakeRect(0,y+82,w-115,25)];
        [self button:f[6] code:19 rect:NSMakeRect(w-110,y+82,110,25)];
        [self button:f[7] code:20 rect:NSMakeRect(0,y+120,w,27)];
        y+=151;
    }
    if ([spec[@"pack"] isKindOfClass:NSString.class]){
        [self label:spec[@"pack"] rect:NSMakeRect(0,y+5,w-75,24)];
        for (NSInteger i=0;i<2;i++){
            if(i&&![spec[@"count"] integerValue])continue;
            NSButton *b=[self button:@"" code:21+i rect:NSMakeRect(w-34*(i+1),y,32,26)];
            b.image=[NSImage imageWithSystemSymbolName:i?@"arrowshape.turn.up.right":@"trash" accessibilityDescription:actions[i]];
            b.toolTip=actions[i];
        }
        y+=32;
    }
    if ([spec[@"status"] length]) {
        [self label:spec[@"status"] rect:NSMakeRect(0,y+5,w,48)];
        y+=55;
    }
    self.start=y;
    NSInteger cols=self.owner.columns;
    self.side=w/cols;
    y+=(([spec[@"count"] integerValue]+cols-1)/cols)*self.side;
    if ([spec[@"more"] length]) {
        [self button:spec[@"more"] code:15 rect:NSMakeRect(w/2-76,y+4,152,25)];
        y+=34;
    }
    self.canvas.frame=NSMakeRect(0,0,w,MAX(y,self.contentSize.height));
}
- (void)refresh:(const FSEmojiFrame *)f state:(FSEmojiState *)out {
    NSDictionary *spec=[NSJSONSerialization JSONObjectWithData:[NSData dataWithBytesNoCopy:(void *)f->media.ptr length:f->media.len freeWhenDone:NO] options:0 error:nil];
    NSMutableDictionary *layout=[spec mutableCopy];
    [layout removeObjectsForKeys:@[@"menus",@"form"]];
    if(f->reset||self.mode!=f->tab||![self.spec isEqual:layout]||fabs(NSWidth(self.canvas.frame)-self.contentSize.width)>0.5){
        self.mode=f->tab;
        self.spec=layout;
        [self build:spec];
    }
    if(f->set_offset||f->reset)[self.canvas scrollPoint:NSZeroPoint];
    NSRect visible=self.canvas.visibleRect;
    size_t cols=self.owner.columns;
    size_t count=[spec[@"count"] unsignedIntegerValue];
    CGFloat side=MAX(self.side,1);
    size_t first=(size_t)floor(MAX(0,NSMinY(visible)-self.start)/side)*cols;
    size_t end=MIN(count,(size_t)ceil(MAX(0,NSMaxY(visible)-self.start)/side)*cols);
    if(out){out->first=first;out->end=end;out->hover=self.hovered;}
    for (NSNumber *key in self.tiles.allKeys) {
        if(key.unsignedIntegerValue<first||key.unsignedIntegerValue>=end){
            [self.tiles[key] removeFromSuperview]; [self.tiles removeObjectForKey:key];
        }
    }
    for(size_t i=first;i<end;i++){
        NSButton *b=self.tiles[@(i)];
        if(!b) {
            b=[NSButton buttonWithTitle:@"" target:self action:@selector(choose:)];
            b.tag=i;b.bordered=NO;b.imagePosition=NSImageOnly;b.imageScaling=NSImageScaleProportionallyUpOrDown;
            b.frame=NSMakeRect((i%cols)*side+3,self.start+(i/cols)*side+3,side-6,side-6);
            [b setAccessibilityLabel:[NSString stringWithFormat:@"%@ %zu",str(f->tabs[f->tab]),i+1]];
            [self.canvas addSubview:b];self.tiles[@(i)]=b;
        }
        if(f->tab==2){
            id members=spec[@"menus"][@(i).stringValue];
            b.enabled=![members isEqual:@NO];
            if(b.enabled&&!b.menu){
                NSMenu *menu=[NSMenu new];
                NSArray *actions=spec[@"actions"];
                void (^add)(NSString *,NSInteger,NSString *,BOOL)=^(NSString *name, NSInteger code,NSString *pack,BOOL checked){
                    NSMenuItem *item=[menu addItemWithTitle:name action:@selector(menuItem:) keyEquivalent:@""];
                    item.target=self;item.tag=code;item.representedObject=@[@(i),pack];item.state=checked?NSControlStateValueOn:NSControlStateValueOff;
                };
                BOOL fav=[spec[@"favorite"] boolValue];
                add(actions[fav?3:2],fav?24:23,@"",NO);
                if([spec[@"recent"] boolValue])add(actions[4],25,@"",NO);
                for(NSArray *p in spec[@"local"])add(p[1],26,[p[0] stringValue],[members containsObject:p[0]]);
                b.menu=menu;
            }
        }
    }
    for(size_t j=0;j<f->count;j++){
        FSPickerTile tile=f->images[j];
        NSButton *b=self.tiles[@(tile.index)];
        if(!b||!tile.w||!tile.h)continue;
        NSBitmapImageRep *rep=[[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:tile.w pixelsHigh:tile.h bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:tile.w*4 bitsPerPixel:32];
        if(!rep.bitmapData)continue;
        memcpy(rep.bitmapData,tile.pixels,tile.w*tile.h*4);
        NSImage *image=[[NSImage alloc] initWithSize:NSMakeSize(tile.w,tile.h)];
        [image addRepresentation:rep];b.image=image;
    }
}
@end

@implementation FSEmojiSearch
- (BOOL)becomeFirstResponder {
    BOOL ok = [super becomeFirstResponder];
    if (ok && !self.programmatic) [self.owner emit:6 text:nil a:0];
    return ok;
}
- (void)controlTextDidChange:(NSNotification *)note {
    NSTextView *editor = (NSTextView *)self.currentEditor;
    if (editor.hasMarkedText) return;
    [self.owner emit:2 text:editor.string ?: self.stringValue a:0];
}
- (void)controlTextDidEndEditing:(NSNotification *)note {
    if (!self.programmatic) [self.owner emit:7 text:nil a:0];
}
- (BOOL)control:(NSControl *)control textView:(NSTextView *)editor doCommandBySelector:(SEL)command {
    if (editor.hasMarkedText) return NO;
    int key;
    if (command == @selector(moveUp:)) key = 1;
    else if (command == @selector(moveDown:)) key = 2;
    else if (command == @selector(moveLeft:)) key = 3;
    else if (command == @selector(moveRight:)) key = 4;
    else if (command == @selector(insertNewline:)) key = 5;
    else if (command == @selector(cancelOperation:)) key = 6;
    else return NO;
    if (self.owner.media && key <= 4) return NO;
    [self.owner emit:3 text:nil a:key];
    return YES;
}
@end

@implementation FSEmojiRowView
- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return NO; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }

- (CGFloat)cell {
    CGFloat s = self.owner.scale ?: 1;
    NSInteger columns = MAX(self.owner.columns, 1);
    return ((NSWidth(self.bounds) / s) - kScrollbar) / columns;
}

- (NSInteger)columnAt:(NSPoint)p {
    if (self.item.header || !self.item.emoji.count) return -1;
    CGFloat s = self.owner.scale ?: 1;
    NSInteger column = (NSInteger)floor((p.x / s) / [self cell]);
    return column >= 0 && column < (NSInteger)self.item.emoji.count ? column : -1;
}

- (void)refresh {
    [self setNeedsDisplay:YES];
    [self setAccessibilityElement:!self.item.header];
    [self setAccessibilityRole:NSAccessibilityGroupRole];
    [self setAccessibilityLabel:self.item.header ? self.item.text : [self.item.emoji componentsJoinedByString:@" "]];
    [self.window invalidateCursorRectsForView:self];
}

- (NSArray *)accessibilityChildren {
    if (self.item.header) return @[];
    NSMutableArray *children = [NSMutableArray new];
    CGFloat s = self.owner.scale ?: 1, cell = [self cell];
    for (NSUInteger i = 0; i < self.item.emoji.count; i++) {
        NSAccessibilityElement *e = [NSAccessibilityElement accessibilityElementWithRole:NSAccessibilityButtonRole
                                                                                   frame:NSZeroRect
                                                                                   label:self.item.emoji[i]
                                                                                  parent:self];
        e.accessibilityFrameInParentSpace = NSMakeRect(i * cell * s, 0, cell * s, kRow * s);
        [children addObject:e];
    }
    return children;
}

- (void)resetCursorRects {
    if (!self.item.header) [self addCursorRect:self.bounds cursor:NSCursor.pointingHandCursor];
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *old in self.trackingAreas) [self removeTrackingArea:old];
    [self addTrackingArea:[[NSTrackingArea alloc]
        initWithRect:NSZeroRect
             options:NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveInActiveApp | NSTrackingInVisibleRect
               owner:self userInfo:nil]];
}
- (void)setHoverFrom:(NSEvent *)event {
    NSInteger column = event ? [self columnAt:[self convertPoint:event.locationInWindow fromView:nil]] : -1;
    if (column != self.hovered) { self.hovered = column; [self setNeedsDisplay:YES]; }
}
- (void)mouseEntered:(NSEvent *)event { [self setHoverFrom:event]; }
- (void)mouseMoved:(NSEvent *)event { [self setHoverFrom:event]; }
- (void)mouseExited:(NSEvent *)event { [self setHoverFrom:nil]; }
// Keep the press here: passed on, NSTableView tracks it and swallows the release.
- (void)mouseDown:(NSEvent *)event {
    NSInteger column = [self columnAt:[self convertPoint:event.locationInWindow fromView:nil]];
    self.pressed = column >= 0 ? self.item.emoji[column] : nil;
}
- (void)mouseUp:(NSEvent *)event {
    NSString *pressed = self.pressed;
    self.pressed = nil;
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    NSInteger column = NSPointInRect(p, self.bounds) ? [self columnAt:p] : -1;
    if (column >= 0 && [self.item.emoji[column] isEqualToString:pressed]) [self.owner emit:1 text:self.item.emoji[column] a:self.item.first + column];
}

- (void)drawRect:(NSRect)dirty {
    FSEmojiItem *item = self.item;
    FSEmojiController *o = self.owner;
    if (!item || !o) return;
    CGFloat s = o.scale ?: 1;
    CGContextRef cg = NSGraphicsContext.currentContext.CGContext;
    CGContextSaveGState(cg);
    CGContextScaleCTM(cg, s, s);
    if (item.header) {
        NSFont *f = [NSFont systemFontOfSize:12.5 weight:NSFontWeightSemibold];
        NSDictionary *a = @{NSFontAttributeName : f, NSForegroundColorAttributeName : o.secondary};
        NSSize size = [item.text sizeWithAttributes:a];
        [item.text drawAtPoint:NSMakePoint(4, kRow - 8 - size.height + (size.height - (f.ascender - f.descender)) / 2)
                withAttributes:a];
        CGContextRestoreGState(cg);
        return;
    }
    CGFloat cell = [self cell];
    NSFont *font = [NSFont systemFontOfSize:24];
    for (NSUInteger i = 0; i < item.emoji.count; i++) {
        CGRect rect = CGRectMake(i * cell, 0, cell, kRow);
        CGRect chip = CGRectInset(rect, 2, 2);
        CGPathRef path = CGPathCreateWithRoundedRect(chip, 6, 6, NULL);
        if ((NSInteger)i == self.selected) {
            CGContextSetFillColorWithColor(cg, [o.accent colorWithAlphaComponent:0.22].CGColor);
            CGContextAddPath(cg, path);
            CGContextFillPath(cg);
            CGContextSetStrokeColorWithColor(cg, o.accent.CGColor);
            CGContextSetLineWidth(cg, 1);
            CGPathRef ring = CGPathCreateWithRoundedRect(CGRectInset(chip, 0.5, 0.5), 5.5, 5.5, NULL);
            CGContextAddPath(cg, ring);
            CGPathRelease(ring);
            CGContextStrokePath(cg);
        } else if ((NSInteger)i == self.hovered) {
            CGContextSetFillColorWithColor(cg, NSColor.quaternarySystemFillColor.CGColor);
            CGContextAddPath(cg, path);
            CGContextFillPath(cg);
        }
        CGPathRelease(path);
        NSDictionary *a = @{NSFontAttributeName : font, NSForegroundColorAttributeName : o.ink};
        NSSize size = [item.emoji[i] sizeWithAttributes:a];
        [item.emoji[i] drawAtPoint:NSMakePoint(CGRectGetMidX(rect) - size.width / 2, CGRectGetMidY(rect) - size.height / 2)
                    withAttributes:a];
    }
    CGContextRestoreGState(cg);
}
@end

@implementation FSEmojiCategories
- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return NO; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }

- (CGFloat)cellWidth {
    CGFloat s = self.owner.scale ?: 1;
    NSUInteger n = MAX(self.glyphs.count, 1);
    return MIN(MAX(((NSWidth(self.bounds) / s) - 4) / n, 24), 36);
}
- (CGFloat)extra {
    CGFloat s = self.owner.scale ?: 1;
    return MAX((NSWidth(self.bounds) / s) - [self cellWidth] * self.glyphs.count, 0) / 2;
}
- (NSInteger)indexAt:(NSPoint)p {
    CGFloat s = self.owner.scale ?: 1, cell = [self cellWidth];
    NSInteger i = (NSInteger)floor(((p.x / s) - [self extra]) / cell);
    return i >= 0 && i < (NSInteger)self.glyphs.count ? i : -1;
}
- (void)rebuildTips {
    [self removeAllToolTips];
    CGFloat s = self.owner.scale ?: 1, cell = [self cellWidth], extra = [self extra];
    for (NSUInteger i = 0; i < self.glyphs.count; i++)
        [self addToolTipRect:NSMakeRect((extra + i * cell) * s, 0, cell * s, cell * s) owner:self userData:(void *)(uintptr_t)i];
}
- (NSString *)view:(NSView *)view stringForToolTip:(NSToolTipTag)tag point:(NSPoint)point userData:(void *)data {
    NSUInteger i = (NSUInteger)(uintptr_t)data;
    return i < self.tips.count ? self.tips[i] : @"";
}
- (void)resetCursorRects { [self addCursorRect:self.bounds cursor:NSCursor.pointingHandCursor]; }
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *old in self.trackingAreas) [self removeTrackingArea:old];
    [self addTrackingArea:[[NSTrackingArea alloc]
        initWithRect:NSZeroRect
             options:NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveInActiveApp | NSTrackingInVisibleRect
               owner:self userInfo:nil]];
}
- (void)hover:(NSEvent *)event {
    NSInteger i = event ? [self indexAt:[self convertPoint:event.locationInWindow fromView:nil]] : -1;
    if (i != self.hovered) { self.hovered = i; [self setNeedsDisplay:YES]; }
}
- (void)mouseEntered:(NSEvent *)event { [self hover:event]; }
- (void)mouseMoved:(NSEvent *)event { [self hover:event]; }
- (void)mouseExited:(NSEvent *)event { [self hover:nil]; }
- (void)mouseUp:(NSEvent *)event {
    NSInteger i = [self indexAt:[self convertPoint:event.locationInWindow fromView:nil]];
    if (i >= 0) [self.owner emit:4 text:self.labels[i] a:0];
}
- (NSArray *)accessibilityChildren {
    NSMutableArray *children = [NSMutableArray new];
    CGFloat s = self.owner.scale ?: 1, cell = [self cellWidth], extra = [self extra];
    for (NSUInteger i = 0; i < self.glyphs.count; i++) {
        NSAccessibilityElement *e = [NSAccessibilityElement accessibilityElementWithRole:NSAccessibilityButtonRole
                                                                                   frame:NSZeroRect
                                                                                   label:self.tips[i]
                                                                                  parent:self];
        e.accessibilityFrameInParentSpace = NSMakeRect((extra + i * cell) * s, 0, cell * s, cell * s);
        [children addObject:e];
    }
    return children;
}
- (void)drawRect:(NSRect)dirty {
    FSEmojiController *o = self.owner;
    CGFloat s = o.scale ?: 1, cell = [self cellWidth], extra = [self extra];
    CGContextRef cg = NSGraphicsContext.currentContext.CGContext;
    CGContextSaveGState(cg);
    CGContextScaleCTM(cg, s, s);
    NSFont *font = [NSFont systemFontOfSize:16];
    for (NSUInteger i = 0; i < self.glyphs.count; i++) {
        CGRect rect = CGRectMake(extra + i * cell, 0, cell, cell);
        CGRect chip = CGRectInset(rect, 2, 2);
        BOOL current = (NSInteger)i == self.current;
        if (current || (NSInteger)i == self.hovered) {
            CGPathRef path = CGPathCreateWithRoundedRect(chip, 6, 6, NULL);
            CGContextSetFillColorWithColor(cg, current ? [o.accent colorWithAlphaComponent:0.22].CGColor
                                                       : NSColor.quaternarySystemFillColor.CGColor);
            CGContextAddPath(cg, path);
            CGContextFillPath(cg);
            CGPathRelease(path);
        }
        NSDictionary *a = @{NSFontAttributeName : font, NSForegroundColorAttributeName : o.ink};
        NSSize size = [self.glyphs[i] sizeWithAttributes:a];
        [self.glyphs[i] drawAtPoint:NSMakePoint(CGRectGetMidX(rect) - size.width / 2, CGRectGetMidY(rect) - size.height / 2)
                     withAttributes:a];
        if (current) {
            CGContextSetFillColorWithColor(cg, o.accent.CGColor);
            CGContextFillRect(cg, CGRectMake(rect.origin.x + 6, CGRectGetMaxY(rect) - 4, cell - 12, 2));
        }
    }
    CGContextRestoreGState(cg);
}
@end

@implementation FSEmojiController
- (void)emit:(int)kind text:(NSString *)text a:(double)a {
    if (!self.notify || self.building) return;
    const char *bytes = text.UTF8String;
    self.notify(kind, (const uint8_t *)bytes, bytes ? strlen(bytes) : 0, a);
}

- (NSInteger)numberOfRowsInTableView:(NSTableView *)tableView { return self.items.count; }
- (BOOL)tableView:(NSTableView *)tableView shouldSelectRow:(NSInteger)row { return NO; }
- (CGFloat)tableView:(NSTableView *)tableView heightOfRow:(NSInteger)row { return kRow * self.scale; }

- (void)configure:(FSEmojiRowView *)view row:(NSInteger)row {
    view.owner = self;
    view.item = row < (NSInteger)self.items.count ? self.items[row] : nil;
    NSInteger column = -1;
    FSEmojiItem *item = view.item;
    if (item && !item.header && self.selected >= item.first && self.selected < item.first + (NSInteger)item.emoji.count)
        column = self.selected - item.first;
    view.selected = column;
    [view refresh];
}

- (NSView *)tableView:(NSTableView *)tableView viewForTableColumn:(NSTableColumn *)column row:(NSInteger)row {
    FSEmojiRowView *view = [tableView makeViewWithIdentifier:@"row" owner:self];
    if (!view) {
        view = [[FSEmojiRowView alloc] initWithFrame:NSZeroRect];
        view.identifier = @"row";
        view.hovered = -1;
    }
    [self configure:view row:row];
    return view;
}

- (void)reconfigureVisible {
    [self.table enumerateAvailableRowViewsUsingBlock:^(NSTableRowView *rowView, NSInteger row) {
        [self configure:[rowView viewAtColumn:0] row:row];
    }];
}

- (void)searchAction:(id)sender {}

- (void)closeReaction:(id)sender {
    [self emit:3 text:nil a:6];
}

- (void)tabChanged:(NSSegmentedControl *)sender {
    [self emit:5 text:nil a:sender.selectedSegment];
}
@end

// ---------------------------------------------------------------------------
// The entry points

static char panelKey;

static NSView *backdrop(NSView *content, CGFloat radius) {
    if (@available(macOS 26.0, *)) {
        NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:NSZeroRect];
        glass.contentView = content;
        glass.cornerRadius = radius;
        return glass;
    }
    NSVisualEffectView *effect = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
    effect.material = NSVisualEffectMaterialPopover;
    effect.blendingMode = NSVisualEffectBlendingModeWithinWindow;
    effect.state = NSVisualEffectStateActive;
    effect.wantsLayer = YES;
    effect.layer.cornerRadius = radius;
    effect.layer.masksToBounds = YES;
    [effect addSubview:content];
    content.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    return effect;
}

static FSEmojiController *controllerFor(NSView *host, BOOL make, FSEmojiEvent notify) {
    FSEmojiController *c = objc_getAssociatedObject(host, &panelKey);
    if (c || !make) return c;
    c = [FSEmojiController new];
    c.host = host;
    c.notify = notify;
    c.items = @[];
    c.scale = 1;
    NSView *body = [[NSView alloc] initWithFrame:NSZeroRect];
    c.body = body;

    FSEmojiSearch *search = [[FSEmojiSearch alloc] initWithFrame:NSZeroRect];
    search.owner = c;
    search.delegate = search;
    search.controlSize = NSControlSizeLarge;
    search.focusRingType = NSFocusRingTypeNone;
    search.sendsSearchStringImmediately = YES;
    [search setAccessibilitySubrole:NSAccessibilitySearchFieldSubrole];
    c.search = search;
    [body addSubview:search];

    NSTableView *table = [[NSTableView alloc] initWithFrame:NSZeroRect];
    table.headerView = nil;
    table.intercellSpacing = NSZeroSize;
    table.backgroundColor = NSColor.clearColor;
    table.selectionHighlightStyle = NSTableViewSelectionHighlightStyleNone;
    table.focusRingType = NSFocusRingTypeNone;
    table.style = NSTableViewStylePlain;
    table.gridStyleMask = NSTableViewGridNone;
    table.columnAutoresizingStyle = NSTableViewLastColumnOnlyAutoresizingStyle;
    NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:@"emoji"];
    column.resizingMask = NSTableColumnAutoresizingMask;
    [table addTableColumn:column];
    table.dataSource = c;
    table.delegate = c;
    c.table = table;
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSZeroRect];
    scroll.drawsBackground = NO;
    scroll.borderType = NSNoBorder;
    scroll.hasVerticalScroller = YES;
    scroll.hasHorizontalScroller = NO;
    scroll.autohidesScrollers = YES;
    scroll.scrollerStyle = NSScrollerStyleOverlay;
    scroll.automaticallyAdjustsContentInsets = NO;
    scroll.documentView = table;
    [scroll setAccessibilityLabel:@"Emoji"];
    c.scroll = scroll;
    [body addSubview:scroll];

    FSEmojiCategories *cats = [[FSEmojiCategories alloc] initWithFrame:NSZeroRect];
    cats.owner = c;
    cats.hovered = -1;
    c.categories = cats;
    [body addSubview:cats];

    NSSegmentedControl *tabs = [NSSegmentedControl segmentedControlWithLabels:@[ @"", @"", @"" ]
                                                                 trackingMode:NSSegmentSwitchTrackingSelectOne
                                                                       target:c
                                                                       action:@selector(tabChanged:)];
    c.tabs = tabs;
    [body addSubview:tabs];

    c.root = backdrop(body, 12);
    [host addSubview:c.root];
    objc_setAssociatedObject(host, &panelKey, c, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return c;
}

// 0 the glyphs, 1 the tooltips, 2 the English keys a jump names.
static NSArray<NSString *> *catStrings(const FSEmojiCat *cats, size_t n, int which) {
    NSMutableArray *out = [NSMutableArray new];
    for (size_t i = 0; i < n; i++) [out addObject:str(which == 0 ? cats[i].glyph : which == 1 ? cats[i].tip : cats[i].key)];
    return out;
}

// Hides the panel (the frame is NULL), or lays it out and updates what changed.
bool fs_emoji_panel(void *view, const FSEmojiFrame *f, FSEmojiState *out, FSEmojiEvent notify) {
    NSView *host = (__bridge NSView *)view;
    NSWindow *window = host.window;
    FSEmojiController *c = controllerFor(host, f && window, notify);
    if (out) memset(out, 0, sizeof *out);
    if (!c) return false;
    c.notify = notify;
    if (!f || !window || f->hidden) {
        if (c.search.currentEditor) {
            c.search.programmatic = YES;
            [window makeFirstResponder:host];
            c.search.programmatic = NO;
        }
        c.root.hidden = YES;
        [c.media removeFromSuperview];
        c.media = nil;
        c.summary.stringValue = @"";
        if (out) { out->exists = 1; out->offset = c.scroll.contentView.bounds.origin.y / c.scale; }
        return true;
    }
    c.building = YES;
    CGFloat backing = window.backingScaleFactor, s = f->ppp / backing;
    BOOL rescaled = fabs(s - c.scale) > 1e-6 || c.columns != (NSInteger)f->columns;
    c.columns = (NSInteger)f->columns;
    c.scale = s;
    c.ink = col(f->text);
    c.secondary = col(f->secondary);
    c.accent = col(f->accent);
    NSRect rect = NSMakeRect(f->x * s, f->y * s, f->w * s, f->h * s);
    if (!host.isFlipped) rect.origin.y = NSHeight(host.bounds) - NSMaxY(rect);
    // Reused panels must stay above a newly mounted transcript or composer.
    // The Rust host withdraws the frame when a sheet or viewer covers it.
    if (host.subviews.lastObject != c.root)
        [host addSubview:c.root positioned:NSWindowAbove relativeTo:nil];
    c.root.hidden = NO;
    if (!NSEqualRects(c.root.frame, rect)) c.root.frame = rect;

    // Lay out the content inside a ten-point margin.
    CGFloat W = f->w, H = f->h, inner = W - 2 * kMargin, picker = H - 2 * kMargin;
    // A reaction trades the bottom switch for a two-line heading.
    CGFloat searchTop = kMargin + (f->reaction ? 44 : 0);
    CGFloat gridTop = searchTop + kSearchHeight + kGap;
    CGFloat gridHeight = picker - 44 - 40 - kSearchHeight - kGap;
    CGFloat catTop = gridTop + gridHeight + kGap;
    CGFloat cell = MIN(MAX((inner - 4) / MAX((CGFloat)f->cat_count, 1), 24), 36);
    c.body.frame = NSMakeRect(0, 0, W * s, H * s);
    // The body is not flipped: lay out from the top.
    BOOL bodyFlipped = c.body.isFlipped;
    CGFloat (^y)(CGFloat top, CGFloat height) = ^CGFloat(CGFloat top, CGFloat height) {
        return bodyFlipped ? top * s : (H - top - height) * s;
    };
    NSRect searchFrame = NSMakeRect(kMargin * s, y(searchTop, kSearchHeight), inner * s, kSearchHeight * s);
    if (!NSEqualRects(c.search.frame, searchFrame)) c.search.frame = searchFrame;
    NSRect scrollFrame = NSMakeRect(kMargin * s, y(gridTop, gridHeight), inner * s, gridHeight * s);
    if (!NSEqualRects(c.scroll.frame, scrollFrame)) c.scroll.frame = scrollFrame;
    NSRect catFrame = NSMakeRect(kMargin * s, y(catTop, cell), inner * s, cell * s);
    if (!NSEqualRects(c.categories.frame, catFrame)) c.categories.frame = catFrame;
    if (f->reaction && !c.title) {
        c.title = [NSTextField labelWithString:@""];
        c.summary = [NSTextField labelWithString:@""];
        for (NSTextField *line in @[c.title, c.summary]) {
            line.lineBreakMode = NSLineBreakByTruncatingTail;
            line.maximumNumberOfLines = 1;
            [c.body addSubview:line];
        }
        NSImage *cross = [NSImage imageWithSystemSymbolName:@"xmark" accessibilityDescription:nil];
        c.dismiss = [NSButton buttonWithImage:cross target:c action:@selector(closeReaction:)];
        c.dismiss.bordered = NO;
        [c.body addSubview:c.dismiss];
    }
    c.title.hidden = c.summary.hidden = c.dismiss.hidden = !f->reaction;
    c.tabs.hidden = f->reaction;
    if (f->reaction) {
        c.title.stringValue = str(f->title);
        c.title.font = [NSFont systemFontOfSize:13 * s weight:NSFontWeightSemibold];
        c.title.textColor = c.ink;
        c.title.frame = NSMakeRect(kMargin * s, y(kMargin, 20), (inner - 32) * s, 20 * s);
        c.summary.stringValue = str(f->summary);
        c.summary.font = [NSFont systemFontOfSize:12 * s];
        c.summary.textColor = c.secondary;
        c.summary.frame = NSMakeRect(kMargin * s, y(kMargin + 21, 17), (inner - 32) * s, 17 * s);
        c.dismiss.frame = NSMakeRect((W - kMargin - 28) * s, y(kMargin, 28), 28 * s, 28 * s);
        c.dismiss.contentTintColor = c.secondary;
        c.dismiss.toolTip = str(f->close);
        [c.dismiss setAccessibilityLabel:c.dismiss.toolTip];
    } else {
        c.summary.stringValue = @"";
        NSSegmentedControl *tabs = c.tabs;
        for (int i = 0; i < 3; i++) [tabs setLabel:str(f->tabs[i]) forSegment:i];
        [tabs sizeToFit];
        CGFloat tabsWidth = NSWidth(tabs.frame);
        tabs.frame = NSMakeRect(MAX((W * s - tabsWidth) / 2, 0), y(kMargin + picker - kSwitchHeight, kSwitchHeight),
                                tabsWidth, kSwitchHeight * s);
        if (tabs.selectedSegment != f->tab) tabs.selectedSegment = f->tab;
    }

    c.scroll.hidden = c.categories.hidden = f->tab != 0;
    if(f->tab){
        if(!c.media){
            c.media=[[FSPickerMedia alloc] initWithFrame:NSZeroRect];
            c.media.owner=c;
            [c.body addSubview:c.media];
        }
        CGFloat h=MAX(0,gridHeight+40);
        c.media.frame=NSMakeRect(kMargin*s,y(gridTop,h),inner*s,h*s);
        [c.media refresh:f state:out];
    }else{
        [c.media removeFromSuperview];
        c.media=nil;
    }
    NSString *hint = str(f->hint);
    if (![c.search.placeholderString isEqualToString:hint]) c.search.placeholderString = hint;
    NSString *label = str(f->label);
    if (![c.scroll.accessibilityLabel isEqualToString:label]) [c.scroll setAccessibilityLabel:label];
    NSTextView *editor = (NSTextView *)c.search.currentEditor;
    if (!editor.hasMarkedText) {
        NSString *query = str(f->query);
        if (![(editor.string ?: c.search.stringValue) isEqualToString:query]) {
            c.search.stringValue = query;
            if (editor) editor.string = query;
        }
    }

    NSTableColumn *column = c.table.tableColumns.firstObject;
    CGFloat width = c.scroll.contentSize.width;
    if (column.width != width) column.width = width;
    if (c.table.rowHeight != kRow * s) c.table.rowHeight = kRow * s;

    BOOL changed = rescaled || f->rows != NULL;
    if (f->rows) {
        NSMutableArray *items = [NSMutableArray arrayWithCapacity:f->row_count];
        for (size_t i = 0; i < f->row_count; i++) {
            FSEmojiItem *item = [FSEmojiItem new];
            item.header = f->rows[i].header;
            item.first = (NSInteger)f->rows[i].first;
            if (item.header) item.text = str(f->rows[i].text);
            else item.emoji = [str(f->rows[i].text) componentsSeparatedByString:@"\x1f"];
            [items addObject:item];
        }
        BOOL sameCount = items.count == c.items.count;
        c.items = items;
        c.selected = f->selected;
        if (sameCount && !rescaled) [c reconfigureVisible];
        else [c.table reloadData];
    } else if (c.selected != f->selected || rescaled) {
        c.selected = f->selected;
        if (rescaled) [c.table reloadData]; else [c reconfigureVisible];
    }
    (void)changed;
    c.categories.glyphs = catStrings(f->cats, f->cat_count, 0);
    c.categories.tips = catStrings(f->cats, f->cat_count, 1);
    c.categories.labels = catStrings(f->cats, f->cat_count, 2);
    c.categories.current = f->cat_current;
    [c.categories rebuildTips];
    [c.categories setNeedsDisplay:YES];
    [c.categories setAccessibilityElement:YES];
    [c.categories setAccessibilityRole:NSAccessibilityGroupRole];

    if (f->set_offset) {
        NSClipView *clip = c.scroll.contentView;
        CGFloat maxOffset = MAX(0, NSHeight(c.table.frame) - NSHeight(clip.bounds));
        [clip scrollToPoint:NSMakePoint(0, MIN(MAX(f->offset * s, 0), maxOffset))];
        [c.scroll reflectScrolledClipView:clip];
    }

    BOOL editing = c.search.currentEditor != nil;
    if (f->focus && !editing && window.isKeyWindow) {
        c.search.programmatic = YES;
        if ([window makeFirstResponder:c.search]) {
            NSTextView *e = (NSTextView *)c.search.currentEditor;
            e.selectedRange = NSMakeRange(e.string.length, 0);
        }
        c.search.programmatic = NO;
    } else if (!f->focus && editing) {
        c.search.programmatic = YES;
        [window makeFirstResponder:host];
        c.search.programmatic = NO;
    }
    c.building = NO;
    if (out) {
        out->exists = 1;
        out->offset = c.scroll.contentView.bounds.origin.y / s;
        out->searching = c.search.currentEditor != nil;
    }
    return true;
}

void fs_emoji_panel_remove(void *view) {
    NSView *host = (__bridge NSView *)view;
    FSEmojiController *c = objc_getAssociatedObject(host, &panelKey);
    if (!c) return;
    c.notify = NULL;
    c.search.delegate = nil;
    [c.root removeFromSuperview];
    objc_setAssociatedObject(host, &panelKey, nil, OBJC_ASSOCIATION_ASSIGN);
}

// The panel as drawn, premultiplied RGBA at the window's pixel scale, for the
// demo's screenshots.
bool fs_emoji_panel_snapshot(void *view, uint8_t **rgba, int32_t *w, int32_t *h, int32_t *x, int32_t *y) {
    NSView *host = (__bridge NSView *)view;
    FSEmojiController *c = objc_getAssociatedObject(host, &panelKey);
    if (!c || c.root.hidden || !host.window) return false;
    CGFloat backing = host.window.backingScaleFactor;
    NSRect bounds = c.root.bounds;
    NSBitmapImageRep *rep = [c.root bitmapImageRepForCachingDisplayInRect:bounds];
    [c.root cacheDisplayInRect:bounds toBitmapImageRep:rep];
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
    NSRect frame = c.root.frame;
    CGFloat top = host.isFlipped ? NSMinY(frame) : NSHeight(host.bounds) - NSMaxY(frame);
    *rgba = out;
    *w = width;
    *h = height;
    *x = (int32_t)lrint(NSMinX(frame) * backing);
    *y = (int32_t)lrint(top * backing);
    return true;
}

void fs_emoji_panel_free(uint8_t *rgba) { free(rgba); }

// Whether Apple Color Emoji lays `text` out as one picture. An emoji newer than
// the installed system falls back to a missing glyph (or to its parts, for a
// sequence), which would draw as a square with a question mark.
bool fs_emoji_system_draws(const uint8_t *text, size_t len) {
    @autoreleasepool {
        NSString *string = [[NSString alloc] initWithBytes:text length:len encoding:NSUTF8StringEncoding];
        if (!string.length) return false;
        CTFontRef font = CTFontCreateWithName(CFSTR("Apple Color Emoji"), 16, NULL);
        if (!font) return false;
        NSAttributedString *attributed =
            [[NSAttributedString alloc] initWithString:string attributes:@{(id)kCTFontAttributeName: (__bridge id)font}];
        CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)attributed);
        bool draws = false;
        // The couple-with-heart sequences keep a second, empty glyph for their
        // variation selector; an unsupported one breaks into three or more.
        unichar heart = 0x2764;
        CFIndex allowed = [string rangeOfString:[NSString stringWithCharacters:&heart length:1] options:NSLiteralSearch].location != NSNotFound ? 2 : 1;
        if (line && CTLineGetGlyphCount(line) <= allowed && CTLineGetGlyphCount(line) >= 1) {
            CFArrayRef runs = CTLineGetGlyphRuns(line);
            if (CFArrayGetCount(runs) == 1) {
                CTRunRef run = CFArrayGetValueAtIndex(runs, 0);
                CGGlyph glyph = 0;
                CTRunGetGlyphs(run, CFRangeMake(0, 1), &glyph);
                NSDictionary *attrs = (__bridge NSDictionary *)CTRunGetAttributes(run);
                CTFontRef used = (__bridge CTFontRef)attrs[(id)kCTFontAttributeName];
                CFStringRef name = used ? CTFontCopyPostScriptName(used) : NULL;
                draws = glyph != 0 && name && CFStringHasPrefix(name, CFSTR("AppleColorEmoji"));
                if (name) CFRelease(name);
            }
        }
        if (line) CFRelease(line);
        CFRelease(font);
        return draws;
    }
}
