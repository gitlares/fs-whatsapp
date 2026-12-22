import AppKit

// AppKit owns the returned views. The only retained FFI value is a static
// event sink. Identifiers are resolved by the originating Rust page.
typealias InspectorEvent = @convention(c) (UnsafePointer<UInt8>?, Int) -> Void

private final class InspectorControl: NSView, NSTextFieldDelegate {
    var notify: InspectorEvent?
    override var isFlipped: Bool { true }

    private func send(_ id: String) {
        let bytes = Array(id.utf8)
        bytes.withUnsafeBufferPointer { notify?($0.baseAddress, $0.count) }
    }

    @objc func press(_ control: NSControl) {
        if let key = control.identifier?.rawValue { send(key) }
    }

    @objc func chosen(_ item: NSMenuItem) {
        if let key = item.representedObject as? String { send(key) }
    }

    @objc func openMenu(_ button: NSButton) {
        button.menu?.popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.maxY), in: button)
    }

    func controlTextDidChange(_ notification: Notification) {
        guard let field = notification.object as? NSTextField,
              let key = field.identifier?.rawValue,
              let editor = field.currentEditor() as? NSTextView,
              !editor.hasMarkedText() else { return }
        send(key + editor.string)
    }

    func control(_ control: NSControl, textView: NSTextView,
                 doCommandBy command: Selector) -> Bool {
        if command == #selector(NSResponder.cancelOperation(_:)) {
            send("cancel")
        } else if command == #selector(NSResponder.insertNewline(_:)) {
            send("save")
        } else {
            return false
        }
        return true
    }

    func configure(_ spec: NSDictionary, width: CGFloat) {
        let id = spec["id"] as? String ?? ""
        let title = spec["title"] as? String ?? ""
        let label = spec["label"] as? String ?? title
        let symbol = spec["symbol"] as? String ?? "ellipsis.circle"
        let kind = spec["t"] as? String ?? "header"
        identifier = NSUserInterfaceItemIdentifier(id)
        let text = NSTextField(labelWithString: title)
        text.lineBreakMode = .byTruncatingTail
        switch kind {
        case "fields":
            let fields = spec["fields"] as? [[String: String]] ?? []
            for (index, item) in fields.enumerated() {
                let field = NSTextField(frame: NSRect(x: 0, y: index * 32, width: Int(width), height: 27))
                field.identifier = NSUserInterfaceItemIdentifier(item["id"] ?? "")
                field.stringValue = item["text"] ?? ""
                field.placeholderString = item["hint"]
                field.setAccessibilityLabel(item["hint"])
                field.delegate = self
                field.autoresizingMask = [.width]
                addSubview(field)
            }
            frame.size.height = CGFloat(fields.count) * 32
        case "permission":
            let toggle = NSSwitch()
            toggle.identifier = identifier
            toggle.target = self
            toggle.action = #selector(press(_:))
            toggle.state = spec["value"] as? Bool == true ? .on : .off
            toggle.isEnabled = spec["enabled"] as? Bool == true
            toggle.setAccessibilityLabel(title)
            toggle.sizeToFit()
            let available = max(60, width - toggle.frame.width - 10)
            text.font = .systemFont(ofSize: 14, weight: .medium)
            text.frame = NSRect(x: 0, y: 2, width: available, height: 19)
            addSubview(text)
            let detail = NSTextField(wrappingLabelWithString: spec["detail"] as? String ?? "")
            detail.font = .systemFont(ofSize: 12.5)
            detail.textColor = .secondaryLabelColor
            detail.preferredMaxLayoutWidth = available
            detail.frame = NSRect(x: 0, y: 22, width: available, height: ceil(detail.intrinsicContentSize.height))
            addSubview(detail)
            frame.size.height = detail.frame.maxY + 4
            toggle.setFrameOrigin(NSPoint(x: width - toggle.frame.width, y: (frame.height - toggle.frame.height) / 2))
            addSubview(toggle)
        default:
            let icon = NSImage(systemSymbolName: symbol, accessibilityDescription: label) ?? NSImage()
            let button = NSButton(image: icon, target: self, action: #selector(press(_:)))
            button.identifier = identifier
            button.isBordered = false
            button.setAccessibilityLabel(label)
            button.frame = NSRect(x: 0, y: 0, width: 30, height: 30)
            addSubview(button)
            if kind == "menu" {
                let menu = NSMenu()
                for item in spec["choices"] as? [[String: String]] ?? [] {
                    let option = menu.addItem(withTitle: item["title"] ?? "", action: #selector(chosen(_:)), keyEquivalent: "")
                    option.target = self
                    option.representedObject = item["id"]
                }
                button.action = #selector(openMenu(_:))
                button.menu = menu
                frame.size.height = 30
            } else {
                button.frame.origin.y = 15
                text.font = .systemFont(ofSize: 16, weight: .semibold)
                text.frame = NSRect(x: 44, y: 19, width: max(1, width - 44), height: 22)
                addSubview(text)
                frame.size.height = 60
            }
        }
    }
}

@_cdecl("fs_info_control")
func fsInfoControl(_ spec: UnsafeRawPointer, _ width: Double,
                   _ notify: @escaping InspectorEvent) -> UnsafeMutableRawPointer {
    let data = Unmanaged<NSDictionary>.fromOpaque(spec).takeUnretainedValue()
    let control = InspectorControl(frame: NSRect(x: 0, y: 0, width: width, height: 0))
    control.notify = notify
    control.configure(data, width: width)
    return Unmanaged.passRetained(control).toOpaque()
}
