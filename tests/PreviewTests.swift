import AppKit

// Viewers leave from the attachment and go back to where it is now. Runs
// without showing a window: every check reads layers and layout.
@main
enum PreviewTests {
    static func check(_ ok: Bool, _ line: Int = #line) {
        if !ok { print("PreviewTests: line \(line)"); exit(1) }
    }

    static func main() {
        _ = NSApplication.shared
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 600, height: 500),
                              styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        let root = NSView(frame: window.contentLayoutRect)
        root.wantsLayer = true
        window.contentView = root
        origins(window, root)
        folding()
        transcript(window, root)
        viewer(window, root)
        thumbnails(window, root)
        print("PreviewTests passed")
    }

    static func origins(_ window: NSWindow, _ root: NSView) {
        let button = NSView(frame: NSRect(x: 40, y: 60, width: 50, height: 30))
        root.addSubview(button)
        PreviewOrigin.mark(button, button.bounds, nil)
        let place = PreviewOrigin.take(in: window)
        check(place?.current == NSRect(x: 40, y: 60, width: 50, height: 30))
        check(PreviewOrigin.take(in: window) == nil)
        // It follows its control, and stays put once that control is replaced.
        button.setFrameOrigin(NSPoint(x: 100, y: 60))
        check(place?.current?.minX == 100)
        button.removeFromSuperview()
        check(place?.current?.minX == 40)
        window.setContentSize(NSSize(width: 610, height: 500))
        check(place?.current == nil)
        window.setContentSize(NSSize(width: 600, height: 500))
    }

    static func folding() {
        let frame = NSRect(x: 100, y: 50, width: 400, height: 300)
        let target = NSRect(x: 20, y: 300, width: 100, height: 60)
        for anchor in [CGPoint.zero, CGPoint(x: 0.5, y: 0.5)] {
            let layer = CALayer()
            layer.anchorPoint = anchor
            layer.frame = frame
            layer.transform = PreviewMotion.folded(layer, frame, target)
            check(abs(layer.frame.midX-target.midX) < 0.01 && abs(layer.frame.midY-target.midY) < 0.01)
            check(abs(layer.frame.width-100) < 0.01)
            layer.transform = PreviewMotion.folded(layer, frame, nil)
            check(abs(layer.frame.midX-frame.midX) < 0.01 && abs(layer.frame.width-352) < 0.01)
        }
    }

    static func media(_ key: UInt64) -> HistoryMedia {
        var card = FSHMedia()
        card.kind = 1
        card.width = 300
        card.height = 200
        let cell = HistoryMedia(card, key: key, ink: .black, dim: .gray, accent: .blue)
        cell.fit(500)
        return cell
    }

    static func transcript(_ window: NSWindow, _ root: NSView) {
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 600, height: 300))
        let text = HistoryText()
        text.frame = NSRect(x: 0, y: 0, width: 600, height: 2000)
        scroll.documentView = text
        root.addSubview(scroll)
        for key in 1...12 as ClosedRange<UInt64> {
            let attachment = NSTextAttachment(data: nil, ofType: nil)
            attachment.attachmentCell = media(key)
            let row = NSMutableAttributedString(attachment: attachment)
            row.append(NSAttributedString(string: "\n"))
            row.addAttribute(.init("FSHKey"), value: NSNumber(value: key), range: NSRange(location: 0, length: row.length))
            text.textStorage!.append(row)
        }
        PreviewOrigin.history = text
        let first = PreviewOrigin.locate(1, -1, in: window)
        check(first != nil && first!.width > 90)
        check(PreviewOrigin.locate(0, -1, in: window) == nil)
        check(PreviewOrigin.locate(99, -1, in: window) == nil)
        check(PreviewOrigin.locate(12, -1, in: window) == nil)
        check(PreviewOrigin.locate(1, 0, in: window) == nil)
        // A viewer over the chat hides it, and it can scroll meanwhile.
        scroll.isHidden = true
        check(PreviewOrigin.locate(1, -1, in: window) == first)
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 40))
        check(PreviewOrigin.locate(1, -1, in: window)!.minY == first!.minY + 40)
        scroll.contentView.scroll(to: .zero)
        scroll.isHidden = false
    }

    static func viewer(_ window: NSWindow, _ root: NSView) {
        let labels = Array(repeating: FSHStr(), count: 28)
        let missing = Array("/nonexistent.jpg".utf8)
        window.orderFrontRegardless()
        defer { window.orderOut(nil) }
        for (row, flies) in [(UInt64(1), true), (12, false)] {
            missing.withUnsafeBufferPointer { path in
                labels.withUnsafeBufferPointer { strings in
                    var frame = FSPhotoFrame()
                    frame.token = row
                    frame.row = row
                    frame.card = -1
                    frame.scale = 1
                    frame.fit = 1
                    frame.background = (255, 255, 255, 255)
                    frame.path = FSHStr(ptr: path.baseAddress, len: path.count)
                    frame.labels = strings.baseAddress
                    frame.selected = .max
                    showNativePhoto(Unmanaged.passUnretained(root).toOpaque(), &frame) { _, _, _, _ in }
                }
            }
            let viewer = root.subviews.compactMap { $0 as? PhotoViewer }.last!
            if !PreviewMotion.still { check(viewer.flying == flies) }
            check(viewer.layer!.animation(forKey: "shade") != nil)
            showNativePhoto(Unmanaged.passUnretained(root).toOpaque(), nil) { _, _, _, _ in }
            // It stays until its way back ends, and lets clicks through.
            check(viewer.superview === root && viewer.hitTest(NSPoint(x: 300, y: 200)) == nil)
            let end = Date(timeIntervalSinceNow: 3)
            while viewer.superview != nil && Date() < end { RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.02)) }
            check(viewer.superview == nil)
        }
    }

    // The album's thumbnails arrive a moment later and shrink the stage. The
    // photo has to change course, not jump to its place.
    static func thumbnails(_ window: NSWindow, _ root: NSView) {
        guard !PreviewMotion.still else { return }
        let url = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("preview-\(UUID().uuidString).png")
        defer { try? FileManager.default.removeItem(at: url) }
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 900, pixelsHigh: 1200, bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        try! bitmap.representation(using: .png, properties: [:])!.write(to: url)
        window.orderFrontRegardless()
        defer { window.orderOut(nil) }
        let labels = Array(repeating: FSHStr(), count: 28), path = Array(url.path.utf8)
        func present(_ count: Int) {
            let tiles = (0..<count).map { i -> FSPhotoTile in var t = FSPhotoTile(); t.key = UInt64(i + 1); return t }
            path.withUnsafeBufferPointer { path in labels.withUnsafeBufferPointer { strings in
                tiles.withUnsafeBufferPointer { tiles in
                    var frame = FSPhotoFrame()
                    frame.token = 40
                    frame.row = 1
                    frame.card = -1
                    frame.scale = 1
                    frame.fit = 1
                    frame.zoom = 1
                    frame.path = FSHStr(ptr: path.baseAddress, len: path.count)
                    frame.labels = strings.baseAddress
                    frame.count = count
                    frame.length = count
                    frame.tiles = tiles.baseAddress
                    showNativePhoto(Unmanaged.passUnretained(root).toOpaque(), &frame) { _, _, _, _ in }
                }
            } }
        }
        func wait(_ done: () -> Bool) {
            let end = Date(timeIntervalSinceNow: 3)
            while !done() && Date() < end { RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.005)) }
        }
        present(0)
        let viewer = root.subviews.compactMap { $0 as? PhotoViewer }.last!
        wait { viewer.landing != nil }
        let first = viewer.landing
        check(first != nil)
        present(3)
        check(viewer.flying && viewer.landing != nil && viewer.landing != first)
        // The first leg's end must not end the flight.
        RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.03))
        check(viewer.flying)
        wait { !viewer.flying }
        check(!viewer.flying)
        showNativePhoto(Unmanaged.passUnretained(root).toOpaque(), nil) { _, _, _, _ in }
        wait { viewer.superview == nil }
        check(viewer.superview == nil)
    }
}
