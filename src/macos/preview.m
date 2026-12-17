// A sheet belongs to one window and one staged file. No shared preview panel
// or data source that could outlive the attachment or its account.
#import <Quartz/Quartz.h>

@interface FSAttachmentSheet : NSPanel
@end
@implementation FSAttachmentSheet
- (void)cancelOperation:(id)sender {
    [self.sheetParent endSheet:self];
}
- (void)performClose:(id)sender {
    [self cancelOperation:sender];
}
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if ((event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask) == NSEventModifierFlagCommand
        && [event.charactersIgnoringModifiers isEqualToString:@"w"]) {
        [self cancelOperation:nil];
        return YES;
    }
    return [super performKeyEquivalent:event];
}
@end

static __weak FSAttachmentSheet *activePreview;

bool fs_preview_active(bool dismiss) {
    if (!NSThread.isMainThread) return false;
    if (dismiss) [activePreview cancelOperation:nil];
    return !dismiss && activePreview != nil;
}

bool fs_whats_preview(const char *path) {
    @autoreleasepool {
        if (![NSThread isMainThread]) return false;
        NSWindow *parent = NSApp.keyWindow ?: NSApp.mainWindow;
        // A click that activates the app can precede the key-window notification.
        if (!parent) {
            for (NSWindow *window in NSApp.windows) {
                if (window.visible && window.canBecomeMainWindow) {
                    parent = window;
                    break;
                }
            }
        }
        if (!parent || parent.attachedSheet || parent.sheetParent) return false;
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        NSRect frame = NSMakeRect(0, 0, MIN(820, parent.frame.size.width * 0.94),
                                  MIN(700, parent.frame.size.height * 0.92));
        FSAttachmentSheet *sheet = [[FSAttachmentSheet alloc] initWithContentRect:frame
            styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskResizable
            backing:NSBackingStoreBuffered defer:YES];
        sheet.releasedWhenClosed = NO;
        sheet.title = url.lastPathComponent;
        NSButton *done = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:@"xmark.circle.fill"
            accessibilityDescription:NSLocalizedString(@"Close", nil)] target:sheet action:@selector(cancelOperation:)];
        done.bordered = NO;
        done.keyEquivalent = @"\033";
        done.frame = NSMakeRect(10, frame.size.height - 34, 26, 26);
        done.autoresizingMask = NSViewMinYMargin;
        [sheet.contentView addSubview:done];
        frame.size.height -= 40;
        QLPreviewView *view = [[QLPreviewView alloc] initWithFrame:frame style:QLPreviewViewStyleNormal];
        if (!view) return false;
        view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        view.autostarts = NO;
        view.shouldCloseWithWindow = NO;
        [sheet.contentView addSubview:view];
        view.previewItem = url;
        activePreview = sheet;
        [parent beginSheet:sheet completionHandler:^(NSModalResponse response) {
            (void)response;
            if (activePreview == sheet) activePreview = nil;
            [view close];
            [sheet close];
        }];
        return true;
    }
}
