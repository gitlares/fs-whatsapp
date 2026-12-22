import AppKit

private var submissions = 0
private func submitFixture(_ target: UnsafeMutableRawPointer, _ bytes: UnsafePointer<UInt8>?, _ count: Int) {
    precondition(String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self) == "fixture")
    submissions += 1
}
private var newChatClicks = 0
private func sidebarClick(_ kind: Int32, _ text: UnsafePointer<UInt8>?, _ count: Int) {
    if kind == 2 { newChatClicks += 1 }
}
private var repaints = 0
private func wake() { repaints += 1 }

@main
struct WorkspaceTests {
    static func main() {
        for scale: CGFloat in [1, 1.25, 2] {
            let bounds = NSRect(x: 12, y: 16, width: 720, height: 600)
            let layout = CommunityLayout(bounds: bounds, scale: scale)
            precondition(layout.header.minY == bounds.minY)
            precondition(layout.header.height == 60 * scale)
            precondition(layout.body.minX - bounds.minX == 20 * scale)
            precondition(layout.body.minX - bounds.minX == bounds.maxX - layout.body.maxX)
            precondition(layout.body.minY - layout.header.maxY == 20 * scale)
            let small = CommunityLayout(bounds: NSRect(x: 0, y: 0, width: 5, height: 10), scale: scale)
            precondition(small.body.isEmpty && small.header.height == 10)
        }
        let primary = NSRect(x: 0, y: 40, width: 1400, height: 900)
        let secondary = NSRect(x: -1100, y: 100, width: 1100, height: 800)
        let saved = NSRect(x: -920, y: 150, width: 810, height: 620)
        precondition(recoveredOrigin(frame: saved, screens: [primary, secondary]) == nil)
        precondition(recoveredOrigin(frame: saved, screens: []) == nil)
        precondition(recoveredOrigin(frame: saved, screens: [primary]) == NSPoint(x: 295, y: 180))
        let large = NSRect(x: -2000, y: 0, width: 1800, height: 1100)
        precondition(recoveredOrigin(frame: large, screens: [primary]) == NSPoint(x: 0, y: -160))
        _ = NSApplication.shared
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1100, height: 760),
                              styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        let root = window.contentView!
        let raw = Unmanaged.passUnretained(root).toOpaque()
        // Exercise the actual AppKit surface, including stale clicks and
        // removal under a full-window overlay. Use only synthetic snapshots.
        do {
            let initialCount = root.subviews.count
            let rect: [Float] = [12, 24, 490, 420]
            let clip: [Float] = [12, 60, 490, 360]
            let scale = Float(window.backingScaleFactor)
            func community(_ owner: String?) -> Int32 {
                let json = owner.map {
                    #"{"subject":"\#($0)","title":"Community","end":{"tag":1,"title":"Back"},"rows":[{"title":"News","tag":2}]}"#
                } ?? ""
                let bytes = Array(json.utf8CString).map { UInt8(bitPattern: $0) }
                return fsCommunitySync(raw, 0, scale, rect, clip, bytes, bytes.count - 1, wake)
            }
            precondition(community("first") == 0)
            precondition(root.subviews.count == initialCount + 1)
            let surface = root.subviews.last!
            precondition(surface.frame.size == NSSize(width: 490, height: 360))
            let content = surface.subviews.first!
            let scroll = content.subviews.compactMap { $0 as? NSScrollView }.first!
            precondition(scroll.frame == CommunityLayout(bounds: content.bounds).body)
            let close = content.subviews.compactMap { $0 as? NSButton }.first!
            close.performClick(nil)
            precondition(community("first") == 1)
            precondition(community("first") == 0)
            close.performClick(nil)
            precondition(community("second") == 0)
            precondition(community(nil) == 0 && root.subviews.count == initialCount)
            repaints = 0
        }
        var sidebar: UnsafeMutableRawPointer?
        var detail: UnsafeMutableRawPointer?
        var inspector: UnsafeMutableRawPointer?
        var kind: Int32 = 0
        var change = 0.0
        func update(_ width: Double = 300, max: Double = 520, zoom: Double = 1,
                    visible: Bool = true, enabled: Bool = true) -> Double {
            kind = 0
            return syncWorkspace(raw, width, 52, 260, max, zoom, visible, enabled, wake, &sidebar, &detail, &inspector, &kind, &change)
        }
        precondition(update() == -1)
        let split = root.subviews.first as! WorkspaceSplit
        let canvas = Unmanaged<NSView>.fromOpaque(detail!).takeUnretainedValue()
        let list = Unmanaged<NSView>.fromOpaque(sidebar!).takeUnretainedValue()
        func check(_ boundary: CGFloat) {
            root.layoutSubtreeIfNeeded()
            precondition(split.arrangedSubviews.count == 3)
            precondition(root.subviews.count == 1)
            precondition(list.frame.maxX == boundary)
            precondition(split.detail.frame.minX == boundary)
            precondition(split.detail.frame.maxX == split.inspector.frame.minX)
            precondition(canvas.convert(NSPoint(x: 555, y: 55), to: list) == NSPoint(x: 555, y: 55))
        }
        check(352)

        // The same button survives layout changes and leaves no hit target under the viewer.
        let ink: [UInt8] = [54, 72, 90, 255]
        for focused in [false, true] {
            let header: [String: Any] = [
                "rect": [52, 0, 300, 600], "title": "Chats", "back": false, "backTitle": "Back",
                "symbol": "square.and.pencil", "tip": "New chat (⌘N)", "query": "Ada", "hint": "Search",
                "search": true, "focus": focused, "clear": "Clear", "top": 160,
                "text": ink, "secondary": ink, "fill": ink, "accent": ink
            ]
            let data = try! JSONSerialization.data(withJSONObject: header)
            data.withUnsafeBytes { bytes in
                fsChatSidebar(sidebar!, window.backingScaleFactor,
                              bytes.bindMemory(to: UInt8.self).baseAddress, data.count, sidebarClick)
            }
        }
        let controls = list.subviews.flatMap { $0.subviews }.compactMap { $0 as? NSButton }.filter { !$0.isHidden }
        precondition(controls.count == 1)
        let compose = controls[0]
        precondition(compose.frame == NSRect(x: 256, y: 15, width: 30, height: 30))
        precondition(compose.toolTip == "New chat (⌘N)" && compose.image != nil)
        compose.performClick(nil)
        precondition(newChatClicks == 1)
        fsChatSidebar(sidebar!, window.backingScaleFactor, nil, 0, sidebarClick)
        precondition(compose.isHiddenOrHasHiddenAncestor)

        // Exercise the real AppKit targets, including removal on transition.
        let names = ["Locked","Enter","Password","Unlock","Forgot","Confirm","Warning","Cancel","Remove"]
            .map { (word: String) in word.withCString { strdup($0)! } }
        defer { names.forEach { free($0) } }
        let labels = names.map { UnsafePointer<CChar>($0) }
        let palette = Array(repeating: UInt8(180), count: 28)
        let scale = Double(window.backingScaleFactor)
        func lock(_ mode: Int32) -> Int32 {
            fsSecureCard(raw, mode, true, scale, labels.map { Optional($0) }, palette, wake, raw, submitFixture)
        }
        precondition(lock(1) == 0)
        let overlay = root.subviews.last!
        let card = overlay.subviews.first!
        let editor = card.subviews.compactMap { $0 as? NSSecureTextField }.first!
        let unlock = card.subviews.compactMap { $0 as? NSButton }.first { $0.title == "Unlock" }!
        precondition(!unlock.isEnabled)
        editor.stringValue = "fixture"
        precondition(lock(1) == 0 && unlock.isEnabled)
        unlock.performClick(nil)
        precondition(lock(1) == 1 && submissions == 1 && editor.stringValue.isEmpty)
        precondition(lock(2) == 0 && editor.isHidden && unlock.title == "Cancel")
        unlock.performClick(nil)
        precondition(lock(2) == 3)
        precondition(lock(0) == 0 && overlay.superview == nil)

        // An asymmetric synthetic frame must stay mirrored across layout.
        // AppKit owns its allocation until the last CGImage consumer releases it.
        let pixels = UnsafeMutableRawPointer.allocate(byteCount: 8, alignment: 4)
        pixels.storeBytes(of: UInt64(0xff00_ff00_ff00_00ff), as: UInt64.self)
        func camera(_ visible: Bool, frame: UnsafeMutableRawPointer? = nil, failed: Bool = false) -> Int32 {
            fsViewfinder(raw, visible, failed, scale, frame, frame.map { UnsafeRawPointer($0) },
                         2, 1, { $0.deallocate() }, labels, palette, wake)
        }
        precondition(camera(true, frame: pixels) == 0)
        let preview = root.subviews.last!
        preview.layoutSubtreeIfNeeded()
        let image = preview.layer!.sublayers!.first { $0.contents != nil && $0.delegate == nil }!
        precondition(image.position == NSPoint(x: preview.bounds.midX, y: preview.bounds.midY))
        precondition(image.affineTransform().a == -1)
        let shutter = preview.subviews.compactMap { $0 as? NSButton }.first { $0.tag == 2 }!
        precondition(shutter.isEnabled)
        shutter.performClick(nil)
        precondition(camera(true) == 2)
        precondition(camera(true, failed: true) == 0 && !shutter.isEnabled && image.isHidden)
        precondition(camera(false) == 0 && preview.superview == nil)

        func voice(_ frame: [Double]?, target: UInt64 = 1) -> Int32 {
            guard let frame else { return fsVoiceBar(raw, nil, nil, nil, false, target, wake) }
            return fsVoiceBar(raw, frame, labels, palette, true, target, wake)
        }
        let bar = [352.0, 60, 748, 44, scale, 0.5]
        precondition(voice(bar) == 0)
        let voiceView = root.subviews.last!
        precondition(voiceView.frame.size == NSSize(width: 748, height: 44))
        for button in voiceView.subviews.compactMap({ $0 as? NSButton }) {
            button.performClick(nil)
            precondition(voice(bar) == Int32(button.tag))
            precondition(voice(bar) == 0)
        }
        voiceView.subviews.compactMap { $0 as? NSButton }.first!.performClick(nil)
        precondition(voice(bar, target: 2) == 0)
        precondition(voice(nil) == 0 && voiceView.superview == nil)
        repaints = 0
        let point = NSPoint(x: 354, y: 120)
        precondition(split.hitTest(point) === split)
        precondition(split.hitTest(NSPoint(x: 10, y: 120)) == nil)
        let button = NSButton(frame: NSRect(x: 500, y: 90, width: 50, height: 30))
        canvas.addSubview(button)
        precondition(split.hitTest(button.convert(NSPoint(x: 10, y: 10), to: root)) === button)
        func mouse(_ type: NSEvent.EventType, _ x: CGFloat) -> NSEvent {
            NSEvent.mouseEvent(with: type, location: NSPoint(x: x, y: 120), modifierFlags: [],
                               timestamp: 0, windowNumber: window.windowNumber, context: nil,
                               eventNumber: 1, clickCount: 1, pressure: 1)!
        }
        split.mouseDown(with: mouse(.leftMouseDown, 354))
        split.mouseDragged(with: mouse(.leftMouseDragged, 404))
        check(402)
        precondition(update() == 350)
        precondition(update(350) == -1)
        split.mouseDragged(with: mouse(.leftMouseDragged, 970))
        split.mouseUp(with: mouse(.leftMouseUp, 970))
        precondition(update(350) == 520)
        precondition(repaints == 2)
        check(572)
        window.setContentSize(NSSize(width: 650, height: 600))
        precondition(update(520, max: 298) == -1)
        check(350)
        window.setContentSize(NSSize(width: 1100, height: 760))
        precondition(update(520) == -1)
        check(572)
        precondition(update(300, zoom: 1.5) == -1)
        check(528)
        precondition(update(enabled: false) == -1)
        precondition(split.hitTest(point) == nil)
        precondition(update(visible: false) == -1)
        precondition(split.isHidden && split.hitTest(point) == nil)
        precondition(update() == -1)
        check(352)
        precondition(split.hitTest(point) === split)
        // #239: drag past the limit and back without releasing the mouse.
        split.mouseDown(with: mouse(.leftMouseDown, 352))
        for step in 1...30 {
            split.mouseDragged(with: mouse(.leftMouseDragged, 352 + 10 * CGFloat(step)))
        }
        check(572)
        for step in 1...40 {
            split.mouseDragged(with: mouse(.leftMouseDragged, 652 - 5 * CGFloat(step)))
        }
        split.mouseUp(with: mouse(.leftMouseUp, 452))
        precondition(update() == 400)
        check(452)
        // Starting two points inside the conversation must never widen the list.
        split.mouseDown(with: mouse(.leftMouseDown, 454))
        for step in 1...6 {
            split.mouseDragged(with: mouse(.leftMouseDragged, 454 - 5 * CGFloat(step)))
            check(452 - 5 * CGFloat(step))
        }
        split.mouseUp(with: mouse(.leftMouseUp, 424))
        precondition(update() == 370)
        check(422)

        finishWorkspace(raw, 1, 180, 0, 318, true)
        precondition(split.inspector.frame.minX == 920)
        precondition(split.hitTest(NSPoint(x: 920, y: 120)) == nil)
        finishWorkspace(raw, 1, 300, 300, 318, true)
        precondition(split.hitTest(NSPoint(x: 800, y: 120)) === split)
        split.mouseDown(with: mouse(.leftMouseDown, 800))
        split.mouseDragged(with: mouse(.leftMouseDragged, 760))
        split.mouseUp(with: mouse(.leftMouseUp, 760))
        precondition(update(370) == -1 && kind == 1 && change == 318)
        check(422)
        precondition(split.inspector.frame.minX == 782)
        precondition(update(370) == -1 && kind == 0)
        finishWorkspace(raw, 2, 320, 260, 398, true)
        split.mouseDown(with: mouse(.leftMouseDown, 780))
        split.mouseDragged(with: mouse(.leftMouseDragged, 803))
        split.mouseUp(with: mouse(.leftMouseUp, 803))
        precondition(update(370) == -1 && kind == 2 && change == 297)
        finishWorkspace(raw, 0, 0, 0, 0, false)
        precondition(split.isHidden && split.inspector.frame.width == 0)
        print("Workspace geometry, input, overlays and saved width passed")
    }
}
