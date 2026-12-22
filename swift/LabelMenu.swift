import AppKit

// NSMenuItem holds its target weakly. The tracking call keeps it alive.
private final class MenuTarget: NSObject {
    var selection: Any?

    @objc func selectItem(_ sender: NSMenuItem) {
        selection = sender.representedObject
    }

    func makeItem(_ title: String, selection: Any) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: #selector(selectItem(_:)), keyEquivalent: "")
        item.target = self
        item.representedObject = selection
        return item
    }
}

private func makeMenu(title: String = "") -> NSMenu {
    let menu = NSMenu(title: title)
    menu.autoenablesItems = false
    return menu
}

private func setLabelDot(_ rgba: UInt32, on item: NSMenuItem) {
    let color = ink(rgba)
    let image = NSImage(size: NSSize(width: 16, height: 16), flipped: false) { rect in
        let circle = NSBezierPath(ovalIn: rect.insetBy(dx: 2, dy: 2))
        color.setFill()
        circle.fill()
        NSColor.labelColor.withAlphaComponent(0.22).setStroke()
        circle.lineWidth = 0.75
        circle.stroke()
        return true
    }
    image.isTemplate = false
    item.image = image
    // The colour identifies the label even when AppKit hides decorative icons.
    #if compiler(>=6.4)
    if #available(macOS 27, *) {
        item.preferredImageVisibility = .visible
    }
    #endif
}

final class SwiftLabelMenu: LabelMenuHost, Sendable {
    func present(token: UInt64, items: [LabelMenuItem], newTitle: String, manageTitle: String) {
        // AppKit enters a nested tracking loop. Start it after the Rust frame.
        DispatchQueue.main.async {
            let target = MenuTarget()
            let menu = makeMenu()
            for label in items {
                let item = target.makeItem(label.name, selection: LabelMenuChoice.toggle(label: label.id))
                setLabelDot(label.rgba, on: item)
                item.state = label.worn ? .on : .off
                menu.addItem(item)
            }
            if !items.isEmpty { menu.addItem(.separator()) }
            menu.addItem(target.makeItem(newTitle, selection: LabelMenuChoice.new))
            menu.addItem(target.makeItem(manageTitle, selection: LabelMenuChoice.manage))
            menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
            labelMenuEmit(token: token, choice: target.selection as? LabelMenuChoice)
        }
    }
}

final class SwiftChatMenu: ChatMenuHost, Sendable {
    func present(token: UInt64, items: [ChatMenuItem], x: Double, y: Double) {
        DispatchQueue.main.async {
            guard let view = NSApp.mainWindow?.contentView else {
                chatMenuEmit(token: token, index: nil)
                return
            }

            let target = MenuTarget()
            let menu = makeMenu()
            let parents = Set(items.compactMap(\.parent))
            var submenus: [UInt32: NSMenu] = [:]

            for (offset, row) in items.enumerated() {
                let index = UInt32(offset)
                let container: NSMenu
                if let parent = row.parent {
                    guard let submenu = submenus[parent] else { continue }
                    container = submenu
                } else {
                    container = menu
                }
                if row.title.isEmpty {
                    container.addItem(.separator())
                    continue
                }

                let item: NSMenuItem
                if parents.contains(index) {
                    item = NSMenuItem(title: row.title, action: nil, keyEquivalent: "")
                    let submenu = makeMenu(title: row.title)
                    item.submenu = submenu
                    submenus[index] = submenu
                } else {
                    item = target.makeItem(row.title, selection: index)
                }
                item.isEnabled = row.enabled
                item.state = row.checked ? .on : .off
                if let rgba = row.rgba {
                    setLabelDot(rgba, on: item)
                } else if !row.symbol.isEmpty {
                    item.image = NSImage(systemSymbolName: row.symbol, accessibilityDescription: nil)
                }
                container.addItem(item)
            }

            let bounds = view.bounds
            let point = NSPoint(x: bounds.minX + x, y: view.isFlipped ? bounds.minY + y : bounds.maxY - y)
            menu.popUp(positioning: nil, at: point, in: view)
            chatMenuEmit(token: token, index: target.selection as? UInt32)
        }
    }
}
