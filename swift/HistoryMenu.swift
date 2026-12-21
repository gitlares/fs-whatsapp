import AppKit

// NSMenu holds its target weakly. Keep the choice local to a single tracking
// loop so dismissal cannot replay the last action.
private final class MessageMenuTarget: NSObject {
    var choice: UInt32?

    @objc func selectItem(_ item: NSMenuItem) {
        choice = UInt32(exactly: item.tag)
    }
}

// Rust invokes both methods on the AppKit thread. Capture the click while
// NSTextView handles it, then open the native menu after layout returns.
final class SwiftHistoryMenu: HistoryMenuHost, @unchecked Sendable {
    private var point: NSPoint?

    func rememberClick() {
        if let event = NSApp.currentEvent, let window = event.window,
           event.type == .rightMouseDown || event.type == .leftMouseDown {
            point = window.convertPoint(toScreen: event.locationInWindow)
        } else {
            point = NSEvent.mouseLocation
        }
    }

    // Shift-F10 has no click. Resolve the point after the requested
    // message has been brought into the visible TextKit window.
    private func keyboardPoint(in view: NSView) -> NSPoint? {
        guard !view.isHidden else { return nil }
        if let text = view as? HistoryText, let rect = text.cursorRect, let window = text.window {
            let shown = rect.intersection(text.visibleRect)
            guard !shown.isEmpty else { return nil }
            return window.convertPoint(toScreen: text.convert(NSPoint(x: shown.midX, y: shown.midY), to: nil))
        }
        for child in view.subviews {
            if let point = keyboardPoint(in: child) { return point }
        }
        return nil
    }

    func choose(items: [HistoryMenuItem], probe: Bool) -> UInt32? {
        defer { point = nil }
        guard let point = point ?? NSApp.keyWindow?.contentView.flatMap(keyboardPoint(in:)),
              !items.isEmpty else { return nil }
        let target = MessageMenuTarget()
        let menu = NSMenu(title: "")
        menu.autoenablesItems = false
        for (index, row) in items.enumerated() {
            if row.title.isEmpty {
                menu.addItem(.separator())
                continue
            }
            let item = NSMenuItem(title: row.title, action: #selector(MessageMenuTarget.selectItem(_:)),
                                  keyEquivalent: "")
            item.target = target
            item.tag = index
            item.isEnabled = row.enabled
            menu.addItem(item)
        }
        if probe {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak menu] in
                menu?.cancelTracking()
            }
        }
        menu.popUp(positioning: nil, at: point, in: nil)
        return target.choice
    }
}
