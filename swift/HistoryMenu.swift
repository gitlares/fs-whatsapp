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

    func choose(items: [HistoryMenuItem], probe: Bool) -> UInt32? {
        defer { point = nil }
        guard let point, !items.isEmpty else { return nil }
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
