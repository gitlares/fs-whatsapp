import AppKit

private var newChatClicks = 0
private func newChat() { newChatClicks += 1 }
private var repaints = 0
private func wake() { repaints += 1 }

@main
struct WorkspaceTests {
    static func main() {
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
        let icon = Array(#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="20" height="20"/></svg>"#.utf8)
        let label = Array("New chat (⌘N)".utf8)
        let ink: [UInt8] = [54, 72, 90, 255]
        let slot = [300.0, 12, 36, 18, Double(window.backingScaleFactor)]
        for focused in [false, true] {
            precondition(fsNewChat(sidebar!, slot, focused, ink, ink, icon, icon.count, label, label.count, newChat))
        }
        let controls = list.subviews.compactMap { $0 as? NSButton }
        precondition(controls.count == 1)
        let compose = controls[0]
        precondition(compose.frame == NSRect(x: 300, y: 12, width: 36, height: 36))
        precondition(compose.toolTip == "New chat (⌘N)" && compose.image?.size.width == 18)
        compose.performClick(nil)
        precondition(newChatClicks == 1)
        precondition(fsNewChat(sidebar!, nil, false, nil, nil, nil, 0, nil, 0, newChat))
        precondition(compose.superview == nil)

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
