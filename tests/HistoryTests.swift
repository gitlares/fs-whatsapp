// Run with scripts/with-build as documented in PLAN-SWIFT.md.
// The window stays offscreen and the pasteboard is private to this test.
import AppKit
import AVFoundation

@main
struct HistoryTests {
    private static func check(_ ok: Bool, line: Int = #line) {
        if !ok {
            print("History check failed at line \(line)")
            exit(1)
        }
    }

    private static var event: (Int32, Int64)?

    // Exercise the bridge with UTF-16 surrogate pairs before two distinct links.
    private static func richText(_ text: HistoryText, _ board: NSPasteboard) {
        let words = ["😃 ", "bold", "italic", "strike", "code", "@Jonas", "▎ ", "first", "second"]
        let flags: [UInt8] = [0, 1, 2, 4, 8, 16, 32, 0, 0]
        let bytes = Array(words.joined().utf8)
        bytes.withUnsafeBufferPointer { buffer in
            var cursor = 0
            let spans = words.enumerated().map { index, word -> FSHSpan in
                let len = word.utf8.count
                let part = FSHStr(ptr: buffer.baseAddress!.advanced(by: cursor), len: len)
                cursor += len
                return FSHSpan(text: part, link: index > 6 ? UInt64(index) : 0, flags: flags[index])
            }
            spans.withUnsafeBufferPointer { runs in
                var item = FSHItem()
                item.key = 1234
                item.spans = runs.baseAddress
                item.span_count = runs.count
                withUnsafePointer(to: &item) { row in
                    var frame = FSHFrame()
                    frame.items = row
                    frame.item_count = 1
                    frame.mode = 1
                    frame.mention = (0, 128, 100, 255)
                    frame.link = (0, 140, 220, 255)
                    text.update(frame)
                }
            }
        }
        text.layout.ensureLayout(for: text.textContainer!)
        let content = text.document.mutableString
        func index(_ word: String) -> Int { content.range(of: word).location }
        func font(_ word: String) -> NSFont { text.document.attribute(.font, at: index(word), effectiveRange: nil) as! NSFont }
        check(NSFontManager.shared.traits(of: font("bold")).contains(.boldFontMask))
        check(NSFontManager.shared.traits(of: font("italic")).contains(.italicFontMask))
        check(font("code").isFixedPitch)
        check(text.document.attribute(.strikethroughStyle, at: index("strike"), effectiveRange: nil) != nil)
        check(text.document.attribute(.foregroundColor, at: index("@Jonas"), effectiveRange: nil) as? NSColor ==
              historyColor((0, 128, 100, 255)))
        text.notify = { HistoryTests.event = ($0, $1) }
        for (word, token) in [("first", 7), ("second", 8)] {
            let start = index(word)
            let rect = text.layout.boundingRect(forGlyphRange: NSRange(location: text.layout.glyphIndexForCharacter(at: start),
                                                                       length: 1), in: text.textContainer!)
            let point = NSPoint(x: rect.midX + text.textContainerOrigin.x, y: rect.midY + text.textContainerOrigin.y)
            check(text.linkToken(at: point) == UInt64(token))
            event = nil
            text.clicked(onLink: "999", at: start)
            check(event == nil)
            text.clicked(onLink: String(token), at: start)
            check(event?.0 == 15 && event?.1 == Int64(token))
            let rightClick = NSEvent.mouseEvent(with: .rightMouseDown, location: text.convert(point, to: nil),
                modifierFlags: [], timestamp: 0, windowNumber: text.window!.windowNumber, context: nil,
                eventNumber: 0, clickCount: 1, pressure: 1)!
            text.rightMouseDown(with: rightClick)
            check(event?.0 == 16 && event?.1 == Int64(token))
        }
        text.setSelectedRange(NSRange(location: 0, length: content.length))
        check(text.writeSelection(to: board, types: [.string]))
        check(board.string(forType: .string) == words.joined())
    }

    // Build a mixed transcript, then prepend and append around a live card.
    private static func media(_ text: HistoryText, _ board: NSPasteboard) {
        func send(_ mode: UInt8, _ key: UInt64, _ kind: UInt8,
                  thumbnail: UnsafeBufferPointer<UInt8>? = nil, sameChat: Bool = false) {
            var card = FSHMedia()
            card.kind = kind
            card.data = thumbnail?.baseAddress
            card.len = thumbnail?.count ?? 0
            card.width = 640
            card.height = 360
            withUnsafePointer(to: &card) { media in
                Array("Caption".utf8).withUnsafeBufferPointer { body in
                    var row = FSHItem()
                    row.key = key
                    row.media = media
                    row.text = FSHStr(ptr: body.baseAddress, len: body.count)
                    withUnsafePointer(to: &row) { item in
                        var f = FSHFrame()
                        f.mode = mode
                        f.same_chat = sameChat ? 1 : 0
                        f.item_count = 1
                        f.items = item
                        text.update(f)
                    }
                }
            }
        }
        send(1, 20, 4)
        send(3, 10, 1)
        send(2, 30, 3)
        text.layout.ensureLayout(for: text.textContainer!)
        func card(_ key: UInt64) -> HistoryMedia {
            let index = text.start(of: key)!
            let a = text.document.attribute(.attachment, at: index, effectiveRange: nil) as! NSTextAttachment
            let cell = a.attachmentCell as! HistoryMedia
            check(cell.key == key)
            return cell
        }
        var sample = FSHMedia()
        sample.kind = 8
        let note = HistoryMedia(sample, key: 80, ink: .black, dim: .gray, accent: .green)
        note.fit(740)
        check(note.cellSize() == NSSize(width: 220, height: 220))
        sample.auxiliary = 1
        for kind: UInt8 in [1, 6] {
            sample.kind = kind
            let extra = HistoryMedia(sample, key: 81, ink: .black, dim: .gray, accent: .green)
            let rect = NSRect(x: 10, y: text.visibleRect.minY + 10, width: 130, height: 100)
            let surface = NSImage(size: text.bounds.size)
            surface.lockFocusFlipped(true)
            extra.paint(rect, in: text)
            surface.unlockFocus()
            check(extra.action(at: NSPoint(x: rect.minX+18, y: rect.minY+18)) == 27)
            check(extra.action(at: NSPoint(x: rect.midX, y: rect.midY)) == 17)
            text.visibleCards.remove(extra)
        }
        // A local thumbnail is independent of permission to fetch the original.
        sample.kind = 1
        sample.auxiliary = 0
        sample.state = 1
        let pending = HistoryMedia(sample, key: 82, ink: .black, dim: .gray, accent: .green)
        let area = NSRect(x: 10, y: text.visibleRect.minY + 10, width: 130, height: 100)
        let previewSurface = NSImage(size: text.bounds.size)
        previewSurface.lockFocusFlipped(true)
        text.notify = { HistoryTests.event = ($0, $1) }
        event = nil
        text.autoDownload = false
        pending.paint(area, in: text)
        text.rewrap()
        check(text.visibleCards.contains(pending))
        pending.paint(area, in: text)
        check(event == nil)
        text.autoDownload = true
        pending.paint(area, in: text)
        check(event?.0 == 18 && event?.1 == 82)
        event = nil
        pending.paint(area, in: text)
        check(event == nil)
        previewSurface.unlockFocus()
        text.autoDownload = false
        text.visibleCards.remove(pending)
        // The hourglass turns in a layer that goes away with the card and
        // never starts over.
        sample.state = 2
        let arriving = HistoryMedia(sample, key: 83, ink: .black, dim: .gray, accent: .green)
        previewSurface.lockFocusFlipped(true)
        arriving.paint(area, in: text)
        previewSurface.unlockFocus()
        check(arriving.waits.count == (text.layer == nil || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0 : 1))
        arriving.releasePreview()
        check(arriving.waits.isEmpty)
        text.visibleCards.remove(arriving)
        let parent = CALayer()
        var glass: HistoryWait? = HistoryWait()
        glass!.place(NSPoint(x: 20, y: 30), color: .white, in: parent, scale: 2)
        let turning = glass!.layer.animation(forKey: "turn")
        glass!.place(NSPoint(x: 40, y: 30), color: .white, in: parent, scale: 2)
        check(turning != nil && glass!.layer.animation(forKey: "turn") === turning)
        check(parent.sublayers?.count == 1 && glass!.layer.position.x == 40 && glass!.layer.contents != nil)
        glass = nil
        check(parent.sublayers?.isEmpty != false)
        let photo = card(10)
        let audio = card(20)
        check(photo.kind == .photo && audio.kind == .audio && card(30).kind == .file)
        check(text.lineY(text.start(of: 20)!) - text.lineY(0) >= photo.cellSize().height)
        check(text.lineY(text.start(of: 30)!) > text.lineY(text.start(of: 20)!))
        text.setSelectedRange(NSRange(location: 0, length: text.start(of: 20)!))
        check(text.writeSelection(to: board, types: [.string]))
        check(board.string(forType: .string) == "Caption")
        text.sizeToFit()
        text.scrollToBeginningOfDocument(nil)
        let image = NSImage(size: text.bounds.size)
        image.lockFocusFlipped(true)
        text.draw(text.visibleRect)
        image.unlockFocus()
        check(text.visibleCards.contains(audio))
        let point = NSPoint(x: audio.rect.midX, y: audio.rect.midY)
        check(text.hit(point)?.0 == 20 && audio.action(at: point) == 1500)
        check(audio.action(at: NSPoint(x: audio.rect.minX+8, y: point.y)) == 17)
        check(audio.action(at: NSPoint(x: audio.rect.maxX-8, y: point.y)) == 19)
        send(1, 40, 5)
        check(text.visibleCards.isEmpty && text.start(of: 20) == nil)
        check(card(40).kind == .link)

        let tiny = NSImage(size: NSSize(width: 8, height: 8))
        tiny.lockFocus()
        NSColor.systemGreen.setFill()
        NSRect(origin: .zero, size: tiny.size).fill()
        tiny.unlockFocus()
        var ready = false
        let previous = text.previewReady
        defer { text.previewReady = previous }
        Array(tiny.tiffRepresentation!).withUnsafeBufferPointer { bytes in
            send(1, 83, 1, thumbnail: bytes)
            text.sizeToFit()
            text.scrollToBeginningOfDocument(nil)
            let first = card(83)
            text.previewReady = { [weak first] rect in
                check(!rect.isEmpty && rect == first?.rect)
                ready = true
            }
            // Use the new document's visible origin after scrolling to the top.
            let visible = NSRect(origin: NSPoint(x: 10, y: text.visibleRect.minY + 10), size: area.size)
            previewSurface.lockFocusFlipped(true)
            first.paint(visible, in: text)
            previewSurface.unlockFocus()
            let limit = Date().addingTimeInterval(2)
            while !ready && Date() < limit {
                RunLoop.current.run(until: Date().addingTimeInterval(0.01))
            }
            check(ready)
            let displayed = first.rect
            check(!displayed.isEmpty)
            send(1, 83, 1, thumbnail: bytes, sameChat: true)
            let rebuilt = card(83)
            check(first !== rebuilt && text.visibleCards.contains(rebuilt))
            check(rebuilt.rect == displayed)
            // A matching row key in a different chat must start empty.
            send(1, 83, 1, thumbnail: bytes)
            check(text.visibleCards.isEmpty && card(83).rect == .zero)
        }
    }

    // Exercise the actual TextKit positions after the borrowed Rust buffers expire.
    private static func panels(_ text: HistoryText, _ board: NSPasteboard) {
        Array("Ada".utf8).withUnsafeBufferPointer { bytes in
            let word = FSHStr(ptr: bytes.baseAddress, len: bytes.count)
            var span = FSHSpan(text: word, link: 0, flags: 1)
            withUnsafePointer(to: &span) { preview in
                var reply = FSHItem()
                reply.key = 70
                reply.text = word
                reply.quote = word
                reply.quote_spans = preview
                reply.quote_count = 1
                reply.reactions = word
                reply.own = 1
                reply.flags = 8
                var call = FSHItem()
                call.key = 71
                call.text = word
                call.flags = 16 | 32 | 64
                [reply, call].withUnsafeBufferPointer { items in
                    var frame = FSHFrame()
                    frame.items = items.baseAddress
                    frame.item_count = items.count
                    frame.mode = 1
                    text.update(frame)
                }
            }
        }
        text.notify = { HistoryTests.event = ($0, $1) }
        for width: CGFloat in [525, 460] {
            text.setFrameSize(NSSize(width: width, height: 500))
            text.rewrap()
            text.layout.ensureLayout(for: text.textContainer!)
            for kind in [HistoryPanel.Kind.quote, .reactions, .call] {
                let x = kind == .call ? 40 : width - 35
                let point = stride(from: CGFloat(0), to: text.bounds.height, by: 2)
                    .map { NSPoint(x: x, y: $0) }.first { text.panelHit($0)?.1 == kind }
                check(point != nil)
                check(text.panelHit(point!)?.0 == (kind == .call ? 71 : 70))
                if kind == .call { continue }
                event = nil
                text.mouseDown(with: NSEvent.mouseEvent(with: .leftMouseDown,
                    location: text.convert(point!, to: nil), modifierFlags: [], timestamp: 0,
                    windowNumber: text.window!.windowNumber, context: nil, eventNumber: 1,
                    clickCount: 1, pressure: 1)!)
                check(event?.0 == (kind == .quote ? 20 : 21) && event?.1 == 70)
            }
        }
        text.setSelectedRange(NSRange(location: 0, length: text.document.length))
        check(text.writeSelection(to: board, types: [.string]))
        check(board.string(forType: .string) == "Ada")
    }

    private static func motion(_ text: HistoryText) {
        var photo = FSHMedia()
        photo.kind = 1
        withUnsafePointer(to: &photo) { media in
            var rows = (0..<4).map { i -> FSHItem in
                var row = FSHItem()
                row.key = UInt64(i + 90)
                row.media = media
                return row
            }
            rows[0].album_len = 4
            rows.withUnsafeBufferPointer { items in
                var f = FSHFrame()
                f.mode = 1
                f.item_count = items.count
                f.items = items.baseAddress
                text.update(f)
            }
        }
        for width: CGFloat in [530, 390] {
            text.setFrameSize(NSSize(width: width, height: 500))
            text.rewrap()
            text.layout.ensureLayout(for: text.textContainer!)
            text.sizeToFit()
            text.scrollToBeginningOfDocument(nil)
            let image = NSImage(size: text.bounds.size)
            image.lockFocusFlipped(true)
            text.draw(text.visibleRect)
            image.unlockFocus()
            let tiles = text.visibleCards.sorted { $0.key < $1.key }
            check(tiles.count == 4)
            check(tiles[1].rect.minX > tiles[0].rect.maxX && tiles[2].rect.minY > tiles[0].rect.maxY)
            for (i, tile) in tiles.enumerated() {
                check(tile.key == UInt64(i + 90) && text.start(of: tile.key) == 0)
                let point = NSPoint(x: tile.rect.midX, y: tile.rect.midY)
                check(text.hit(point)?.0 == tile.key)
                event = nil
                text.mouseDown(with: NSEvent.mouseEvent(with: .leftMouseDown,
                    location: text.convert(point, to: nil), modifierFlags: [], timestamp: 0,
                    windowNumber: text.window!.windowNumber, context: nil, eventNumber: 1,
                    clickCount: 1, pressure: 1)!)
                check(event?.0 == 17 && event?.1 == Int64(tile.key))
            }
        }
        // Decode the bundled WebP on demand. A second image must arrive
        // without retaining a predecoded frame array.
        let card = text.visibleCards.first!
        let assets = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("assets/demo")
        func waitFor(_ ready: () -> Bool) -> Bool {
            let deadline = Date().addingTimeInterval(4)
            while !ready() && Date() < deadline {
                RunLoop.main.run(until: Date().addingTimeInterval(0.02))
            }
            return ready()
        }
        var animation: HistoryMotion? = HistoryMotion(card: card, view: text,
            path: assets.appendingPathComponent("stickers/astronaut-float.webp").path)
        check(waitFor { animation?.image != nil })
        let first = animation?.image
        check(waitFor { animation?.image !== first })
        animation = nil
        var loop: HistoryMotion? = HistoryMotion(card: card, view: text,
            path: assets.appendingPathComponent("videos/launch.mp4").path)
        check(waitFor {
            guard loop != nil, let player = text.layer?.sublayers?
                .compactMap({ ($0 as? AVPlayerLayer)?.player }).first else { return false }
            return player.isMuted && player.currentTime().seconds > 0.04
        })
        loop = nil
        check(text.layer?.sublayers?.contains(where: { $0 is AVPlayerLayer }) != true)

        var movie = FSHMovie()
        movie.key = 10
        movie.serial = 2
        movie.width = 2
        movie.height = 2
        [UInt8](repeating: 255, count: 16).withUnsafeBufferPointer {
            movie.rgba = $0.baseAddress
            text.showMovie(movie)
        }
        check(text.movie.image?.size.width == 2)
        text.discardCards(all: true)
        check(text.movie.image == nil && text.visibleCards.isEmpty)
    }

    private static var expectedGalleryToken: UInt64 = 0
    private static var galleryFactor = 0.0

    private static func gallery(_ host: NSView) {
        let view = Unmanaged.passUnretained(host).toOpaque()
        let path = Array(URL(fileURLWithPath: "packaging/macos/FS-Wink-Plano.png").path.utf8)
        let photoLabel = Array("Photo".utf8)
        var frame = FSPhotoFrame()
        frame.token = 9
        frame.fit = 1
        frame.zoom = 1
        frame.scale = 1
        frame.count = 3
        frame.length = 3
        frame.selected = 1
        frame.lights = 78
        var title = "Rust Berlin"
        func present(missing: Bool = false) {
            expectedGalleryToken = frame.token
            path.withUnsafeBufferPointer { p in
                frame.path = missing ? FSHStr() : FSHStr(ptr: p.baseAddress, len: p.count)
                var items = [FSPhotoTile]()
                for index in 0..<3 {
                    var tile = FSPhotoTile()
                    tile.key = UInt64(index + 7)
                    tile.path = frame.path
                    items.append(tile)
                }
                photoLabel.withUnsafeBufferPointer { photo in
                    var labels = Array(repeating: FSHStr(), count: 28)
                    labels[15] = FSHStr(ptr: photo.baseAddress, len: photo.count)
                    Array(title.utf8).withUnsafeBufferPointer { heading in
                        frame.title = FSHStr(ptr: heading.baseAddress, len: heading.count)
                        labels.withUnsafeBufferPointer { strings in
                            frame.labels = strings.baseAddress
                            items.withUnsafeBufferPointer { tiles in
                                frame.tiles = tiles.baseAddress
                                showNativePhoto(view, &frame, { token, kind, value, factor in
                                    HistoryTests.check(token == HistoryTests.expectedGalleryToken)
                                    HistoryTests.event = (kind, Int64(bitPattern: value))
                                    HistoryTests.galleryFactor = factor
                                })
                            }
                        }
                    }
                }
            }
        }
        event = nil
        present()
        let timeout = Date(timeIntervalSinceNow: 3)
        while event == nil && Date() < timeout {
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.02))
        }
        check(event?.0 == 16)
        let viewer = host.subviews.first as! PhotoViewer
        let buttons = viewer.subviews.compactMap { $0 as? NSButton }.filter { $0.tag < 14 && !$0.isBordered }
        check(buttons.count == 14)
        check(buttons[6].isHidden)
        buttons[3].performClick(nil)
        check(event?.0 == 3)
        host.window!.setContentSize(NSSize(width: 510, height: 460))
        frame.markup = 1
        present()
        check(host.subviews.count == 1 && viewer.frame == host.bounds)
        check(!buttons[6].isHidden && buttons[11].frame.minX >= frame.lights)
        func press(_ key: UInt16, _ characters: String = "", modifiers: NSEvent.ModifierFlags = []) {
            let stroke = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: modifiers,
                timestamp: 0, windowNumber: host.window!.windowNumber, context: nil, characters: characters,
                charactersIgnoringModifiers: characters, isARepeat: false, keyCode: key)!
            host.window!.firstResponder!.keyDown(with: stroke)
        }
        press(48)
        check(host.window!.firstResponder === buttons[0])
        press(36)
        check(event?.0 == 0)
        press(123)
        check(event?.0 == 12)
        press(124)
        check(event?.0 == 13)
        press(53)
        check(event?.0 == 0)
        buttons[11].performClick(nil)
        check(event?.0 == 11)
        let zoomShortcuts: [(UInt16, String, Int32)] = [(24, "+", 3), (27, "-", 5), (29, "0", 18)]
        for (key, character, kind) in zoomShortcuts {
            press(key, character, modifiers: [.command, .shift])
            check(event?.0 == kind && viewer.bounds.size == host.bounds.size)
        }

        let heading = viewer.subviews.compactMap { $0 as? PhotoHeading }.first!
        let label = heading.subviews.first as! NSTextField
        let names = [("holiday_photo_from_the_beach_with_everyone_at_sunset.jpg", false),
                     ("תמונה_מהחופשה_בים_עם_כל_המשפחה_בשקיעה_הארוכה.jpg", true)]
        for (name, rtl) in names {
            title = name
            present()
            check(heading.frame.minX >= frame.lights && heading.frame.width > 0)
            check(heading.frame.maxX < buttons[11].frame.minX)
            check(heading.layer?.masksToBounds == true && heading.toolTip == name)
            check(label.stringValue == name && viewer.accessibilityLabel() == name)
            heading.useReducedMotion(false)
            let overflow = label.frame.width - heading.bounds.width
            check(overflow > 0)
            check(rtl ? label.frame.maxX == heading.bounds.maxX : label.frame.minX == 0)
            let scroll = label.layer!.animation(forKey: "titleScroll") as! CAKeyframeAnimation
            let travel = Double(overflow) / 40
            let cycle = 2 * (3 + travel)
            check(abs(scroll.duration - cycle) < 0.001 && scroll.repeatCount == .infinity)
            check(scroll.keyTimes?.map(\.doubleValue) == [0, 3, 3 + travel, 6 + travel, cycle].map { $0 / cycle })
            let distance = Double(rtl ? overflow : -overflow)
            check((scroll.values as? [NSNumber])?.map(\.doubleValue) == [0, 0, distance, distance, 0])
            present()
            check(label.layer!.animation(forKey: "titleScroll")?.beginTime == scroll.beginTime)
            heading.useReducedMotion(true)
            check(label.layer!.animation(forKey: "titleScroll") == nil)
            check(label.frame == heading.bounds && label.lineBreakMode == .byTruncatingTail)
        }
        heading.useReducedMotion(false)
        title = String(repeating: "Very long photo name ", count: 200)
        present()
        check(label.layer!.animation(forKey: "titleScroll") == nil)
        check(label.frame == heading.bounds && heading.toolTip == title)
        heading.useReducedMotion(NSWorkspace.shared.accessibilityDisplayShouldReduceMotion)
        title = "Photo"
        host.window!.setContentSize(NSSize(width: 700, height: 460))
        present()
        check(label.layer!.animation(forKey: "titleScroll") == nil)
        host.window!.setContentSize(NSSize(width: 510, height: 460))
        present()

        func controls(_ parent: NSView) -> [NSButton] {
            parent.subviews.flatMap { child in
                if let button = child as? NSButton { return [button] }
                return controls(child)
            }
        }
        func mouse(_ type: NSEvent.EventType, at point: NSPoint, clicks: Int = 1) -> NSEvent {
            NSEvent.mouseEvent(with: type, location: viewer.convert(point, to: nil),
                modifierFlags: [], timestamp: 0, windowNumber: host.window!.windowNumber,
                context: nil, eventNumber: 0, clickCount: clicks, pressure: 1)!
        }
        let tiles = controls(viewer).filter { $0.accessibilityLabel()?.hasPrefix("Photo ") == true }
            .sorted { $0.frame.minX < $1.frame.minX }
        check(tiles.count == 3)
        let squares = tiles.map { $0.layer!.sublayers!.first! }
        let initial = squares.map(\.frame)
        check(initial[0].width < initial[1].width)
        let hover = mouse(.mouseMoved, at: .zero)
        tiles[0].mouseEntered(with: hover)
        check(squares[0].frame.width > initial[1].width && squares[0].frame.midY < initial[0].midY)
        tiles[0].mouseExited(with: hover)
        check(squares[0].frame == initial[0])
        tiles[0].performClick(nil)
        check(event?.0 == 14 && event?.1 == 7)
        frame.selected = 0
        present()
        check(squares[0].frame.width == initial[1].width && squares[1].frame.width == initial[0].width)
        press(124)
        check(event?.0 == 13)
        frame.selected = 1
        present()
        check(squares.map(\.frame) == initial)

        let viewport = viewer.layer!.sublayers!.first!
        let photo = viewport.sublayers!.first!
        let stage = viewport.frame
        let center = NSPoint(x: stage.midX, y: stage.midY)
        func picture() -> NSRect { photo.frame.offsetBy(dx: stage.minX, dy: stage.minY) }
        func zoom(_ scale: CGFloat? = nil) {
            frame.fit = scale == nil ? 1 : 0
            frame.zoom = Float(scale ?? 1)
            present()
        }
        func near(_ a: CGFloat, _ b: CGFloat) -> Bool { abs(a-b) < 0.01 }
        let fitted = picture()
        let fitScale = fitted.width / 1024
        check(fitScale > 0 && fitScale < 1)
        viewer.mouseMoved(with: mouse(.mouseMoved, at: center))
        check(!buttons[12].isHidden && !buttons[13].isHidden)
        check(buttons[12].frame.minX == 12 && buttons[13].frame.maxX == stage.maxX - 12)
        check(buttons[12].frame.midY == stage.midY && buttons[13].frame.midY == stage.midY)
        buttons[13].performClick(nil)
        check(event?.0 == 13)
        buttons[12].performClick(nil)
        check(event?.0 == 12)
        viewer.mouseExited(with: hover)
        check(buttons[12].isHidden && buttons[13].isHidden)

        let wheelModifiers: [NSEvent.ModifierFlags] = [[], [.command], [.control]]
        for modifiers in wheelModifiers {
            for (notch, factor) in [(1.0, 1.25), (-1.0, 0.8)] {
                event = nil
                viewer.scroll(at: center, x: 0, y: 0, notches: notch, precise: false, modifiers: modifiers)
                check(event?.0 == 15 && near(galleryFactor, factor))
            }
        }
        // Feed the magnification factor through the same route as AppKit's pinch event.
        viewer.zoom(at: center, by: 1.2)
        check(event?.0 == 15 && near(galleryFactor, 1.2))
        zoom(fitScale * galleryFactor)
        check(near(picture().width, fitted.width * 1.2))

        zoom(1)
        let beforePan = picture()
        event = nil
        viewer.scroll(at: center, x: 0, y: -60, notches: 0, precise: true, modifiers: [])
        check(event == nil && near(picture().minY, beforePan.minY - 60))
        check(near(picture().width, beforePan.width))
        let beforeDrag = picture()
        viewer.mouseDown(with: mouse(.leftMouseDown, at: center))
        let end = NSPoint(x: center.x + 65, y: center.y - 100)
        viewer.mouseDragged(with: mouse(.leftMouseDragged, at: end))
        viewer.mouseUp(with: mouse(.leftMouseUp, at: end))
        check(event == nil && near(picture().minX, beforeDrag.minX + 65) && near(picture().minY, beforeDrag.minY - 100))

        zoom()
        zoom(1)
        let spot = NSPoint(x: center.x - 120, y: center.y - 70)
        let beforeWheel = picture()
        let fraction = NSPoint(x: (spot.x-beforeWheel.minX)/beforeWheel.width,
                               y: (spot.y-beforeWheel.minY)/beforeWheel.height)
        viewer.scroll(at: spot, x: 0, y: 0, notches: 1, precise: false, modifiers: [])
        zoom(galleryFactor)
        let afterWheel = picture()
        check(near(afterWheel.minX + fraction.x*afterWheel.width, spot.x))
        check(near(afterWheel.minY + fraction.y*afterWheel.height, spot.y))

        zoom()
        let clicked = NSPoint(x: fitted.midX, y: fitted.minY + 0.4*fitted.height)
        viewer.mouseDown(with: mouse(.leftMouseDown, at: clicked, clicks: 2))
        check(event?.0 == 4)
        zoom(1)
        let actual = picture()
        check(near(actual.width, 1024) && near(actual.midX, center.x))
        check(near(actual.minY + 0.4*actual.height, center.y))
        viewer.mouseDown(with: mouse(.leftMouseDown, at: center, clicks: 2))
        check(event?.0 == 4)
        zoom()
        check(picture() == fitted)
        for factor in [0.8, 0.512] {
            zoom(fitScale * factor)
            event = nil
            viewer.mouseDown(with: mouse(.leftMouseDown, at: center))
            viewer.mouseUp(with: mouse(.leftMouseUp, at: center))
            check(event == nil)
            let beside = NSPoint(x: picture().minX - 20, y: center.y)
            viewer.mouseDown(with: mouse(.leftMouseDown, at: beside))
            check(event?.0 == 0)
        }
        zoom()

        // One AppKit viewer throughout photo, motion clip and pending download.
        frame.motion = 1
        present()
        let motion = controls(viewer).first { $0.tag == 24 }!
        check(!motion.isHidden)
        motion.performClick(nil)
        check(event?.0 == 24)
        frame.clip = 1
        frame.motion = 2
        frame.token = 10
        present()
        check(host.subviews.first === viewer && buttons[2...6].allSatisfy(\.isHidden))
        event = nil
        viewer.copy(nil)
        check(event == nil)
        press(49)
        check(event?.0 == 20)
        frame.movie.key = 42
        frame.movie.serial = 1
        frame.movie.playing = 1
        frame.movie.speed = 1
        frame.movie.width = 3
        frame.movie.height = 2
        [UInt8](repeating: 200, count: 24).withUnsafeBufferPointer { rgba in
            var movie = frame.movie
            movie.rgba = rgba.baseAddress
            frame.movie = movie
            present()
        }
        frame.movie.rgba = nil
        press(123)
        check(event?.0 == 25)
        press(124)
        check(event?.0 == 26)
        event = nil
        press(124, modifiers: .command)
        check(event == nil)
        for tag in [21, 22] {
            let button = controls(viewer).first { $0.tag == tag }!
            check(!button.isHiddenOrHasHiddenAncestor)
            button.performClick(nil)
            check(event?.0 == Int32(tag))
        }
        // End playback without changing the item. The poster must be the
        // original still, even if its asynchronous load finishes later.
        let play = controls(viewer).first { $0.tag == 20 && $0.superview?.superview === viewer }!
        let display = play.superview!.layer!.sublayers!.first { $0.contents != nil && $0.delegate == nil }!
        frame.movie = FSHMovie()
        present()
        let deadline = Date(timeIntervalSinceNow: 3)
        while display.contents == nil && Date() < deadline {
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.02))
        }
        check(!play.isHidden && display.contents != nil)
        let poster = display.contents as! CGImage
        check(poster.width > 3 && poster.width == poster.height)
        frame.motion = 0
        frame.clip = 0
        frame.token = 11
        frame.downloading = 1
        present(missing: true)
        check(controls(viewer).allSatisfy { $0.tag != 21 })
        let download = controls(viewer).first { $0.tag == 20 }!
        check(!download.isHidden && !download.isEnabled && buttons[1].isHidden)
        frame.downloading = 0
        present(missing: true)
        download.performClick(nil)
        check(event?.0 == 20)
        frame.token = 12
        frame.unreadable = 1
        present(missing: true)
        check(!download.isHidden && download.tag == 1 && !buttons[1].isHidden)
        download.performClick(nil)
        check(event?.0 == 1)
        frame.unreadable = 0
        frame.token = 13
        present()
        check(download.isHidden && !buttons[2].isHidden && !buttons[6].isHidden)
        press(53)
        check(event?.0 == 0)
        showNativePhoto(view, nil, { _,_,_,_ in })
        check(host.subviews.isEmpty)
    }

    static func main() {
        _ = NSApplication.shared
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 700, height: 500),
                              styleMask: [.titled], backing: .buffered, defer: false)
        let host = window.contentView!
        let view = Unmanaged.passUnretained(host).toOpaque()
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        var state = FSHState()
        var frame = FSHFrame()
        frame.ppp = window.backingScaleFactor
        frame.w = 700
        frame.h = 500
        frame.inset_top = 60
        frame.inset_bottom = 50

        func sync(_ mode: UInt8, _ keys: Range<Int>) {
            let body = Array("Hola 😃\r\nmañana".utf8)
            let header = Array("[12:00] A: ".utf8)
            body.withUnsafeBufferPointer { bytes in
                header.withUnsafeBufferPointer { prefix in
                    let items = keys.map { key -> FSHItem in
                        var item = FSHItem()
                        item.key = UInt64(key)
                        item.own = UInt8(key % 2)
                        item.selectable = key == 131 ? 0 : 1
                        item.tick = 4
                        item.text = FSHStr(ptr: bytes.baseAddress, len: bytes.count)
                        item.header = FSHStr(ptr: prefix.baseAddress, len: prefix.count)
                        return item
                    }
                    items.withUnsafeBufferPointer { rows in
                        frame.mode = mode
                        frame.items = rows.baseAddress
                        frame.item_count = rows.count
                        check(syncHistory(view, &frame, &state, { HistoryTests.event = ($0, $1) }))
                        frame.items = nil
                        frame.item_count = 0
                    }
                }
            }
        }

        Array("Messages with Ada".utf8).withUnsafeBufferPointer { bytes in
            frame.list_label = FSHStr(ptr: bytes.baseAddress, len: bytes.count)
            sync(1, 100..<180)
            frame.list_label = FSHStr()
        }
        check(state.messages == 80 && state.at_bottom == 1 && state.bottom_key == 179)
        let surface = host.subviews.compactMap { $0 as? HistorySurface }.first!
        let scroll = surface.subviews.compactMap { $0 as? NSScrollView }.first!
        check(scroll.accessibilityLabel() == "Messages with Ada")
        sync(0, 0..<0)
        check(scroll.accessibilityLabel() != "Messages with Ada")
        let text = scroll.documentView as! HistoryText
        // Recenter in both directions. The retained text and its row keys
        // must match a fresh rebuild, including emoji and inline line breaks.
        let original = NSAttributedString(attributedString: text.document)
        // Read ticks are drawn as one mark, on our own messages only.
        var marks = [HistoryTick]()
        original.enumerateAttribute(.attachment, in: NSRange(location: 0, length: original.length)) { value, _, _ in
            if let mark = (value as? NSTextAttachment)?.attachmentCell as? HistoryTick { marks.append(mark) }
        }
        check(marks.count == 40 && marks.allSatisfy { $0.tick == 4 && $0.cellSize().width < 20 })
        check(!original.string.contains("✓"))
        frame.same_chat = 1
        frame.reuse_start = 30
        frame.reuse_count = 50
        sync(1, 70..<150)
        check(text.start(of: 70) == 0 && text.start(of: 149) != nil && text.start(of: 150) == nil)
        frame.reuse_start = 0
        sync(1, 100..<180)
        check(text.document.isEqual(to: original))
        frame.reuse_count = 0
        frame.same_chat = 0
        let start = text.start(of: 110)!
        func copied(until key: UInt64) -> String? {
            text.setSelectedRange(NSRange(location: start, length: text.start(of: key)! - start))
            check(text.writeSelection(to: board, types: [.string]))
            return board.string(forType: .string)
        }
        check(copied(until: 111) == "Hola 😃\nmañana")
        check(copied(until: 112) == "[12:00] A: Hola 😃\nmañana\n[12:00] A: Hola 😃\nmañana")
        let glyph = text.layout.glyphIndexForCharacter(at: start)
        let used = text.layout.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil)
        let point = NSPoint(x: 30, y: used.midY + text.textContainerOrigin.y)
        check(text.hit(point)?.0 == 110)
        check(text.hit(NSPoint(x: 650, y: point.y), beside: true)?.0 == 110)
        // Arrow navigation must leave a visible message where it is and
        // reveal a distant one without hiding it under either glass band.
        func key(_ code: UInt16, _ modifiers: NSEvent.ModifierFlags = []) -> NSEvent {
            NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: modifiers,
                             timestamp: 0, windowNumber: 0, context: nil, characters: "2",
                             charactersIgnoringModifiers: "2", isARepeat: false, keyCode: code)!
        }
        check(text.navigation(key(19, .control)) == 0)
        check(text.navigation(key(19, [.control, .shift])) == nil)
        check(text.navigation(key(126)) == nil)
        let endOffset = state.offset
        frame.cursor = 178
        frame.scroll_key = 178
        sync(0, 0..<0)
        check(text.cursor == 178 && state.offset == endOffset)
        for (index, code) in [126, 125, 115, 119, 116, 121].enumerated() {
            check(text.navigation(key(UInt16(code))) == Int64(index + 1))
        }
        check(text.navigation(key(126, .option)) == nil)
        frame.cursor = 110
        frame.scroll_key = 110
        sync(0, 0..<0)
        check(text.cursorRect!.minY - state.offset >= 63 && state.offset < endOffset)
        let previousOffset = state.offset
        frame.scroll_key = 0
        frame.blocked = 1
        sync(0, 0..<0)
        check(text.cursor == 0 && state.offset == previousOffset)
        check(text.navigation(key(19, .control)) == nil)
        frame.blocked = 0
        frame.scroll_key = 165
        frame.cursor = 165
        sync(0, 0..<0)
        check(text.cursorRect!.maxY - state.offset <= 447 && state.offset > previousOffset)
        frame.cursor = 0
        frame.scroll_key = 130
        sync(0, 0..<0)
        frame.scroll_key = 0
        let anchor = state.top_key
        let y = text.lineY(text.start(of: anchor)!) - state.offset
        check(state.at_bottom == 0 && abs(text.lineY(text.start(of: 130)!) - state.offset - 68) <= 1)
        let held = state.offset
        // With both strips over messages, a preview in the middle should
        // draw neither strip. One at the top only needs the upper strip.
        do {
            let frost = HistoryFrost()
            let bands = NSView(frame: scroll.frame)
            frost.attach(to: bands)
            var f = frame
            f.band.shown = 1
            f.band.rect = (0, 0, 700, 60)
            f.bottom_band.shown = 1
            f.bottom_band.rect = (0, 450, 700, 50)
            let mask = scroll.layer?.mask
            defer { scroll.layer?.mask = mask }
            check(frost.apply(f, scale: 1, area: bands.bounds, scroll: scroll))
            func rendered() -> [Bool] {
                bands.subviews.map { $0.layer?.sublayers?.first?.contents != nil }
            }
            let middle = NSRect(x: 20, y: held + 150, width: 100, height: 80)
            frost.refresh(text, scroll: scroll, preview: middle)
            check(rendered() == [false, false])
            frost.refresh(text, scroll: scroll, preview: middle.offsetBy(dx: 0, dy: -140))
            check(rendered() == [true, false])
            frost.refresh(text, scroll: scroll, preview: nil)
            check(rendered() == [true, true])
            frost.releaseBuffers()
            check(rendered() == [false, false])
        }
        frame.selecting = 1
        [UInt64(130)].withUnsafeBufferPointer { ids in
            frame.selected = ids.baseAddress
            frame.selected_count = ids.count
            sync(0, 0..<0)
            frame.selected = nil
            frame.selected_count = 0
        }
        let checks = text.subviews.compactMap { $0 as? NSButton }
        check(!checks.isEmpty && checks.count < 20)
        check(!checks.contains { $0.identifier?.rawValue == "131" })
        let selected = checks.first { $0.identifier?.rawValue == "130" }!
        check(selected.state == .on && state.top_key == anchor)
        text.notify = { kind, key in HistoryTests.event = (kind, key) }
        selected.performClick(nil)
        check(event?.0 == 29 && event?.1 == 130)
        func pointer(_ type: NSEvent.EventType, at key: Int, shift: Bool = false) -> NSEvent {
            let button = checks.first { $0.identifier?.rawValue == String(key) }!
            let target = NSPoint(x: 120, y: button.frame.midY)
            return NSEvent.mouseEvent(with: type, location: text.convert(target, to: nil),
                modifierFlags: shift ? [.shift] : [], timestamp: 0, windowNumber: window.windowNumber,
                context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
        }
        text.mouseDown(with: pointer(.leftMouseDown, at: 132, shift: true))
        text.mouseUp(with: pointer(.leftMouseUp, at: 132, shift: true))
        check(event?.0 == 30 && event?.1 == 132)
        text.mouseDown(with: pointer(.leftMouseDown, at: 130))
        text.mouseDragged(with: pointer(.leftMouseDragged, at: 132))
        check(event?.0 == 33 && event?.1 == 132)
        text.mouseUp(with: pointer(.leftMouseUp, at: 132))
        check(event?.0 == 34)
        event = nil
        frame.blocked = 1
        sync(0, 0..<0)
        check(!selected.isEnabled && surface.hitTest(NSPoint(x: 80, y: 250)) == nil)
        frame.blocked = 0
        frame.selecting = 0
        [80.0, 200, 120, 90, 120, 210, 100, 80].withUnsafeBufferPointer { holes in
            frame.cutouts = holes.baseAddress
            frame.cutout_count = 2
            sync(0, 0..<0)
            frame.cutout_count = 0
            frame.cutouts = nil
        }
        check(selected.superview == nil && surface.layer?.mask != nil)
        let overlap = NSPoint(x: 150, y: 250)
        check(surface.hitTest(overlap) == nil)
        let clip = (surface.layer?.mask as! CAShapeLayer).path!
        check(!clip.contains(overlap) && clip.contains(NSPoint(x: 340, y: 250)))
        check(scroll.layer?.mask is CAGradientLayer)
        check(surface.hitTest(NSPoint(x: 300, y: 250)) != nil)
        sync(0, 0..<0)
        check(surface.layer?.mask == nil && surface.hitTest(overlap) != nil)
        check(state.top_key == anchor && abs(state.offset - held) <= 1)
        check(syncHistory(view, nil, &state, { _, _ in }) && scroll.isHidden)
        sync(0, 0..<0)
        check(!scroll.isHidden && state.top_key == anchor && abs(state.offset - held) <= 1)
        sync(3, 90..<100)
        check(state.top_key == anchor && state.messages == 90)
        frame.w = 525
        sync(0, 0..<0)
        check(state.top_key == anchor && abs(text.lineY(text.start(of: anchor)!) - state.offset - y) <= 1)
        sync(1, 85..<180)
        check(state.top_key == anchor && abs(text.lineY(text.start(of: anchor)!) - state.offset - y) <= 1)
        sync(2, 180..<181)
        check(state.top_key == anchor)
        sync(2, 181..<182)
        check(state.at_bottom == 1 && state.bottom_key == 181)
        frame.page = -2
        sync(0, 0..<0)
        check(state.top_key == 85 && state.at_bottom == 0)
        frame.page = 1
        let oldOffset = state.offset
        sync(0, 0..<0)
        frame.page = 0
        // Page Down animates unless Reduce Motion is active.
        RunLoop.current.run(until: Date().addingTimeInterval(0.30))
        sync(0, 0..<0)
        check(state.offset > oldOffset && state.at_bottom == 0)
        func newest() -> NSButton? {
            func find(_ view: NSView) -> NSButton? {
                if let button = view as? NSButton, button.tag == 44 { return button }
                return view.subviews.lazy.compactMap(find).first
            }
            return find(surface).flatMap { $0.isHiddenOrHasHiddenAncestor ? nil : $0 }
        }
        frame.tail = 0
        sync(0, 0..<0)
        check(newest() != nil)
        event = nil
        newest()?.performClick(nil)
        check(event?.0 == 44)
        frame.tail = 1
        frame.scroll_bottom = 1
        sync(0, 0..<0)
        check(state.at_bottom == 1 && newest() == nil)
        frame.scroll_bottom = 0
        check(syncHistory(view, nil, &state, { _, _ in }) && scroll.isHidden)
        sync(0, 0..<0)
        check(!scroll.isHidden && host.subviews.count == 1)
        // Dragging must leave the existing transcript and scroll position
        // intact. An empty chat clears it without inserting a fake message.
        let overlay = surface.subviews.compactMap { $0 as? HistoryOverlay }.first!
        func hasNotice() -> Bool { overlay.subviews.contains { $0 is HistoryNotice } }
        let beforeDrop = state.offset
        Array("Test".utf8).withUnsafeBufferPointer { bytes in
            frame.blocked = 1
            frame.drop_title = FSHStr(ptr: bytes.baseAddress, len: bytes.count)
            frame.drop_chat = frame.drop_title
            sync(0, 0..<0)
            check(hasNotice() && state.messages == 97 && abs(state.offset - beforeDrop) <= 1)
            check(surface.hitTest(NSPoint(x: 300, y: 250)) == nil)
            frame.blocked = 0
            frame.drop_title = FSHStr()
            frame.drop_chat = FSHStr()
            sync(0, 0..<0)
            check(!hasNotice() && state.bottom_key == 181)
            frame.status = FSHStr(ptr: bytes.baseAddress, len: bytes.count)
            sync(1, 0..<0)
            check(hasNotice() && state.messages == 0 && text.string.isEmpty)
            frame.status = FSHStr()
        }
        sync(1, 200..<203)
        check(!hasNotice() && state.messages == 3 && state.bottom_key == 202)
        // Rust lends choice records for the duration of syncHistory only.
        func ballot(_ mode: UInt8, blocked: Bool = false, contact: Bool = false, width: Double = 700) {
            var f = FSHFrame()
            f.ppp = frame.ppp
            f.w = width
            f.h = 500
            f.inset_top = 60
            f.inset_bottom = 50
            f.mode = mode
            f.blocked = blocked ? 1 : 0
            Array("Workshop".utf8).withUnsafeBufferPointer { bytes in
                let title = FSHStr(ptr: bytes.baseAddress, len: bytes.count)
                let specs = contact ? [(11, 0), (18, 38), (19, 39)] : [(1, 36), (2, 5000), (2, 5001), (3, 0), (4, 37)]
                let choices = specs.map { kind, code in
                    var record = FSHChoice()
                    record.kind = UInt8(kind)
                    record.code = Int32(code)
                    record.label = title
                    record.selected = code == 5000 ? 1 : 0
                    record.enabled = code == 5001 ? 0 : 1
                    return record
                }
                choices.withUnsafeBufferPointer { list in
                    var item = FSHItem()
                    item.key = 405
                    item.text = title
                    item.choices = list.baseAddress
                    item.choice_count = list.count
                    withUnsafePointer(to: &item) { pointer in
                        f.items = mode == 1 ? pointer : nil
                        f.item_count = mode == 1 ? 1 : 0
                        check(syncHistory(view, &f, &state, { HistoryTests.event = ($0, $1) }))
                    }
                }
            }
        }
        func options() -> [HistoryChoiceButton] { text.subviews.compactMap { $0 as? HistoryChoiceButton } }
        event = nil
        ballot(1, blocked: true)
        check(options().isEmpty)
        ballot(0)
        check(event?.0 == 36 && event?.1 == 405)
        event = nil
        text.refreshChoices()
        check(event == nil && options().count == 3)
        check(text.string.filter { $0 == "\u{fffc}" }.count == 5)
        let vote = options().first { $0.tag == 5000 }!
        check(vote.state == .on && vote.frame.intersects(text.visibleRect))
        check(options().first { $0.tag == 5001 }?.isEnabled == false)
        vote.performClick(nil)
        check(event?.0 == 5000 && event?.1 == 405)
        options().first { $0.tag == 37 }!.performClick(nil)
        check(event?.0 == 37 && event?.1 == 405)
        ballot(0, blocked: true)
        check(options().isEmpty)
        sync(1, 100..<180)
        check(options().isEmpty)
        ballot(1, contact: true)
        check(options().count == 2)
        let chat = options().first { $0.tag == 38 }!
        let add = options().first { $0.tag == 39 }!
        check(!chat.frame.intersects(add.frame) && chat.frame.minY == add.frame.minY)
        let bubble = text.hit(NSPoint(x: add.frame.midX, y: add.frame.midY))?.1
        check((bubble?.maxX ?? 0) >= add.frame.maxX + 12)
        chat.performClick(nil)
        check(event?.0 == 38 && event?.1 == 405)
        ballot(0, contact: true, width: 300)
        check(chat.frame.maxY <= add.frame.minY)
        add.performClick(nil)
        check(event?.0 == 39 && event?.1 == 405)
        ballot(0, blocked: true, contact: true)
        check(options().isEmpty)
        event = nil
        chat.performClick(nil)
        check(event == nil)
        func carousel(_ width: Double, mode: UInt8) {
            var f = FSHFrame()
            f.mode = mode
            f.w = width
            f.h = 500
            f.ppp = window.backingScaleFactor
            Array("Copy code".utf8).withUnsafeBufferPointer { bytes in
                let title = FSHStr(ptr: bytes.baseAddress, len: bytes.count)
                var choices = [FSHChoice](repeating: FSHChoice(), count: 5)
                for i in choices.indices {
                    choices[i].kind = 7
                    choices[i].label = title
                    choices[i].enabled = 1
                    choices[i].code = -Int32(3 * i + 3)
                }
                choices.withUnsafeBufferPointer { buttons in
                    let slides = buttons.indices.map { i -> FSHSlide in
                        var slide = FSHSlide()
                        slide.picture = buttons[i].code + 2
                        slide.buttons = buttons.baseAddress!.advanced(by: i)
                        slide.button_count = 1
                        return slide
                    }
                    slides.withUnsafeBufferPointer { list in
                        var item = FSHItem()
                        item.key = 409
                        item.slides = list.baseAddress
                        item.slide_count = list.count
                        withUnsafePointer(to: &item) { row in
                            f.items = mode == 1 ? row : nil
                            f.item_count = mode == 1 ? 1 : 0
                            check(syncHistory(view, &f, &state, { HistoryTests.event = ($0, $1) }))
                        }
                    }
                }
            }
        }
        func controls(_ parent: NSView) -> [NSButton] {
            if let button = parent as? NSButton { return [button] }
            return parent.subviews.flatMap(controls)
        }
        func currentStrip() -> HistoryStrip {
            let strips = text.subviews.compactMap { $0 as? HistoryStrip }
            check(strips.count == 1)
            return strips[0]
        }
        carousel(700, mode: 1)
        let strip = currentStrip()
        let initial = controls(strip)
        check(initial.filter { $0.tag < -1 }.count < 5)
        event = nil
        let previousY = scroll.contentView.bounds.minY
        initial.first { $0.tag == 1 }!.performClick(nil)
        check(event == nil && strip.cell.offset == strip.cell.step && scroll.contentView.bounds.minY == previousY)
        check(!controls(strip).contains { $0.tag == -3 })
        controls(strip).first { $0.tag == -6 }!.performClick(nil)
        check(event?.0 == -6 && event?.1 == 409)
        let horizontal = strip.subviews.compactMap { $0 as? NSScrollView }.first!
        func wheel(_ dx: Int32) {
            let cg = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2,
                             wheel1: 0, wheel2: dx, wheel3: 0)!
            horizontal.scrollWheel(with: NSEvent(cgEvent: cg)!)
        }
        wheel(-32)
        check(horizontal.contentView.bounds.minX > strip.cell.step)
        wheel(32)
        check(horizontal.contentView.bounds.minX == strip.cell.step)
        check(scroll.contentView.bounds.minY == previousY)
        carousel(700, mode: 1)
        check(currentStrip().cell.offset == 308)
        carousel(360, mode: 0)
        check(currentStrip().frame.width <= 360 && currentStrip().cell.offset > 0)
        controls(currentStrip()).first { $0.tag == -1 }!.performClick(nil)
        check(currentStrip().cell.offset < 308)
        sync(1, 100..<180)
        check(!text.subviews.contains { $0 is HistoryStrip })
        richText(text, board)
        media(text, board)
        panels(text, board)
        motion(text)
        removeHistory(view)
        check(host.subviews.isEmpty)
        gallery(host)
        print("History tests passed")
    }
}
