import AppKit

// A separate target for each tracking session. NSMenuItem only retains its
// target weakly, so keep it alive until popUp returns, including on Escape.
private final class LabelMenuTarget: NSObject {
    var choice: LabelMenuChoice?

    @objc func selectItem(_ sender: NSMenuItem) {
        choice = sender.representedObject as? LabelMenuChoice
    }

    func makeMenu(_ items: [LabelMenuItem], newTitle: String, manageTitle: String) -> NSMenu {
        let menu = NSMenu(title: "")
        menu.autoenablesItems = false
        @discardableResult
        func add(_ title: String, _ action: LabelMenuChoice) -> NSMenuItem {
            let item = NSMenuItem(title: title, action: #selector(selectItem(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = action
            menu.addItem(item)
            return item
        }

        for label in items {
            let item = add(label.name, .toggle(label: label.id))
            let color = ink(label.rgba)
            item.image = NSImage(size: NSSize(width: 10, height: 10), flipped: false) { rect in
                color.setFill()
                NSBezierPath(ovalIn: rect.insetBy(dx: 0.5, dy: 0.5)).fill()
                return true
            }
            item.state = label.worn ? .on : .off
        }
        if !items.isEmpty { menu.addItem(.separator()) }
        add(newTitle, .new)
        add(manageTitle, .manage)
        return menu
    }
}

final class SwiftLabelMenu: LabelMenuHost, Sendable {
    func present(token: UInt64, items: [LabelMenuItem], newTitle: String, manageTitle: String) {
        // AppKit enters a nested tracking loop. Start it after the Rust frame.
        DispatchQueue.main.async {
            let target = LabelMenuTarget()
            let menu = target.makeMenu(items, newTitle: newTitle, manageTitle: manageTitle)
            menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
            labelMenuEmit(token: token, choice: target.choice)
        }
    }
}
