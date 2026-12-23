// Pasting reads a private pasteboard here: never the reader's own clipboard.
#include "../src/macos/composer.m"

static int pictures;
static void heard(int kind, const uint8_t *text, size_t len, int64_t a, int64_t b) { pictures += kind == FSCPaste; }

static void expect(BOOL ok, const char *what) {
    if (ok) return;
    fprintf(stderr, "composer paste: %s\n", what);
    exit(1);
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        FSComposerText *text = [[FSComposerText alloc] initWithFrame:NSMakeRect(0, 0, 300, 80)];
        text.fontSize = 14;
        text.notifyRust = heard;
        text.ownUndo = [NSUndoManager new];
        text.delegate = text;
        text.allowsUndo = YES;
        NSImage *image = [NSImage imageWithSize:NSMakeSize(4, 4) flipped:NO drawingHandler:^BOOL(NSRect r) {
            NSRectFill(r);
            return YES;
        }];
        NSPasteboard *board = [NSPasteboard pasteboardWithUniqueName];
        text.board = board;
        void (^copy)(NSString *, NSString *, BOOL) = ^(NSString *plain, NSString *html, BOOL picture) {
            [board clearContents];
            if (plain) [board setString:plain forType:NSPasteboardTypeString];
            if (html) [board setString:html forType:NSPasteboardTypeHTML];
            if (picture) [board setData:image.TIFFRepresentation forType:NSPasteboardTypeTIFF];
        };
        copy(@"uno\r\ndos", nil, NO);
        [text paste:nil];
        expect([text.string isEqualToString:@"uno\ndos"] && !pictures, "plain text goes in");
        text.selectedRange = NSMakeRange(0, 3);
        copy(@"celda", @"<b>celda</b>", YES);
        [text paste:nil];
        expect([text.string isEqualToString:@"celda\ndos"] && !pictures, "a spreadsheet's text beats its picture");
        copy(@"https://example.org/a.png", @"<img>", YES);
        [text paste:nil];
        expect(pictures == 1, "a browser's picture is a picture");
        copy(nil, nil, YES);
        [text paste:nil];
        expect(pictures == 2 && [text.string isEqualToString:@"celda\ndos"], "a picture alone is a picture");
        NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@""];
        expect([text validateMenuItem:item], "the menu offers to paste a picture");
        [board clearContents];
        [board writeObjects:@[[NSURL fileURLWithPath:@"/bin/ls"]]];
        expect([text validateMenuItem:item], "the menu offers to paste a file");
        [text paste:nil];
        expect(pictures == 3 && [text.string isEqualToString:@"celda\ndos"], "a file is attached");
        [board clearContents];
        // Not through the menu: AppKit would look at the real clipboard.
        expect(!FSBoardAttaches(board), "an empty clipboard attaches nothing");
        text.editable = NO;
        copy(nil, nil, YES);
        expect(![text validateMenuItem:item], "a read-only field offers nothing");
        copy(@"no", nil, NO);
        [text paste:nil];
        expect([text.string isEqualToString:@"celda\ndos"], "a read-only field stays as it is");
        [board releaseGlobally];
    }
    return 0;
}
