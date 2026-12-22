import AppKit

private typealias Row = [String: Any]
private var chatRowsKey: UInt8 = 0
public typealias ChatRowAction = @convention(c) (UInt64, Int32) -> Void

@_cdecl("fs_chat_accessories")
public func syncChatRows(_ raw: UnsafeMutableRawPointer, _ token: UInt64, _ pixels: Double,
                         _ bytes: UnsafePointer<UInt8>, _ count: Int, _ thumb: UnsafePointer<UInt8>,
                         _ length: Int, _ notify: @escaping ChatRowAction) {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let previous = objc_getAssociatedObject(host, &chatRowsKey) as? ConversationRows
    if token == 0 { conversationChipClick = nil }
    else { conversationChipClick = { notify(token, $0) } }
    guard count > 0 else {
        previous?.removeFromSuperview()
        if previous != nil {
            objc_setAssociatedObject(host, &chatRowsKey, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
        return
    }
    let view = previous ?? ConversationRows()
    if previous == nil {
        host.addSubview(view)
        objc_setAssociatedObject(host, &chatRowsKey, view, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    view.click = conversationChipClick
    let scale = CGFloat(pixels) / (host.window?.backingScaleFactor ?? 1)
    if view.frame != host.bounds { view.frame = host.bounds }
    let logical = NSRect(x: 0, y: 0, width: host.bounds.width / scale, height: host.bounds.height / scale)
    if view.bounds != logical { view.bounds = logical }
    view.update(Data(bytes: bytes, count: count), Data(bytes: thumb, count: length))
}

private class ChatStack: NSView {
    override var isFlipped: Bool { true }
}

private final class RecordingWave: NSView {
    var levels = [Double]()
    override func draw(_ dirtyRect: NSRect) {
        NSColor.secondaryLabelColor.setFill()
        let count = max(1, Int(bounds.width / 4))
        for (index, level) in levels.suffix(count).enumerated() {
            let height = max(2, min(1, CGFloat(level)) * bounds.height)
            NSBezierPath(roundedRect: NSRect(x: CGFloat(index * 4), y: bounds.midY - height / 2,
                                            width: 2, height: height), xRadius: 1, yRadius: 1).fill()
        }
    }
}

private final class ConversationRows: ChatStack {
    var click: ((Int32) -> Void)?
    private var data = Data()
    private var jpeg = Data()
    private var accent = NSColor.controlAccentColor
    private var scrollOffset: CGFloat = 0
    private weak var scroll: NSScrollView?
    private var lastChoices = [String]()

    override func hitTest(_ point: NSPoint) -> NSView? {
        let hit = super.hitTest(point)
        return hit === self ? nil : hit
    }

    private func rect(_ row: Row) -> NSRect {
        guard let r = row["rect"] as? [Double], r.count == 4 else { return .zero }
        return NSRect(x: r[0], y: r[1], width: r[2], height: r[3])
    }

    private func mount(_ frame: NSRect) -> ChatStack {
        let content = ChatStack(frame: NSRect(origin: .zero, size: frame.size))
        let glass = historyGlassSurface(content)
        glass.frame = frame
        roundHistoryGlass(glass, min(15, frame.height / 2))
        content.frame = glass.bounds
        addSubview(glass)
        return content
    }

    @objc private func press(_ sender: NSButton) {
        if let menu = sender.menu {
            let action = click
            action?(-3)
            defer { action?(-4) }
            menu.popUp(positioning: nil, at: .zero, in: sender)
        } else { click?(Int32(sender.tag)) }
    }
    @objc private func choose(_ item: NSMenuItem) { click?(Int32(item.tag)) }

    private func menu(_ rows: [Row]) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        for row in rows {
            let item = NSMenuItem(title: row["title"] as? String ?? "", action: #selector(choose(_:)), keyEquivalent: "")
            item.target = self
            item.tag = row["index"] as? Int ?? 0
            item.isEnabled = row["enabled"] as? Bool ?? true
            if let symbol = row["icon"] as? String, !symbol.isEmpty {
                item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            }
            menu.addItem(item)
        }
        return menu
    }

    private func makeButton(_ spec: Row) -> NSButton {
        let title = spec["title"] as? String ?? ""
        let button = NSButton(title: title, target: self, action: #selector(press(_:)))
        button.tag = spec["index"] as? Int ?? 0
        button.isBordered = false
        button.isEnabled = spec["enabled"] as? Bool ?? true
        button.toolTip = title
        button.setAccessibilityLabel(title)
        button.contentTintColor = accent
        if let icon = spec["icon"] as? String, !icon.isEmpty {
            button.image = NSImage(systemSymbolName: icon, accessibilityDescription: title)
            button.imagePosition = .imageOnly
        }
        if let rows = spec["items"] as? [Row] { button.menu = menu(rows) }
        return button
    }

    private func label(_ text: String, _ size: CGFloat, _ strong: Bool, _ color: NSColor, _ rect: NSRect) -> NSTextField {
        let field = NSTextField(labelWithString: text)
        field.font = .systemFont(ofSize: size, weight: strong ? .semibold : .regular)
        field.maximumNumberOfLines = 1
        field.lineBreakMode = .byTruncatingTail
        field.textColor = color
        field.frame = rect
        return field
    }

    private func suggestions(_ items: [Row], _ selected: Int, _ view: ChatStack) {
        let clip = NSScrollView(frame: view.bounds.insetBy(dx: 4, dy: 4))
        clip.drawsBackground = false
        clip.hasVerticalScroller = true
        clip.scrollerStyle = .overlay
        let stack = ChatStack(frame: NSRect(x: 0, y: 0, width: clip.contentSize.width, height: CGFloat(items.count * 34)))
        for (i, item) in items.enumerated() {
            let option = makeButton(item)
            option.frame = NSRect(x: 0, y: CGFloat(i * 34), width: stack.bounds.width, height: 34)
            option.alignment = .left
            option.contentTintColor = .labelColor
            option.font = .systemFont(ofSize: 13)
            option.lineBreakMode = .byTruncatingTail
            option.title = "   " + option.title
            if i == selected {
                option.wantsLayer = true
                option.layer?.backgroundColor = accent.withAlphaComponent(0.17).cgColor
                option.layer?.cornerRadius = 9
                option.setAccessibilitySelected(true)
            }
            stack.addSubview(option)
        }
        clip.documentView = stack
        view.addSubview(clip)
        let choices = items.compactMap { $0["title"] as? String }
        if choices == lastChoices { clip.contentView.scroll(to: NSPoint(x: 0, y: scrollOffset)) }
        lastChoices = choices
        if stack.subviews.indices.contains(selected) { stack.scrollToVisible(stack.subviews[selected].frame) }
        scroll = clip
    }

    private func strip(_ row: Row) {
        let view = mount(rect(row))
        if let items = row["choices"] as? [Row] {
            suggestions(items, row["selected"] as? Int ?? 0, view)
            return
        }
        let height = view.bounds.height
        var right = view.bounds.width - 8
        for spec in (row["buttons"] as? [Row] ?? []).reversed() {
            let button = makeButton(spec)
            let width = button.image == nil ? min(right, button.intrinsicContentSize.width + 16) : 38
            right -= width
            button.frame = NSRect(x: right, y: 0, width: width, height: height)
            view.addSubview(button)
        }
        var left: CGFloat = 14
        if row["thumbnail"] as? Bool == true, !jpeg.isEmpty, let image = NSImage(data: jpeg) {
            let thumb = NSImageView(frame: NSRect(x: left, y: 6, width: 44, height: 44))
            thumb.image = image
            thumb.imageScaling = .scaleProportionallyUpOrDown
            view.addSubview(thumb)
            left += 52
        }
        if let percent = row["progress"] as? Double {
            let meter = NSProgressIndicator(frame: NSRect(x: left, y: height / 2 - 8, width: 16, height: 16))
            meter.style = .spinning
            meter.isIndeterminate = percent == 0
            meter.doubleValue = percent
            if meter.isIndeterminate { meter.startAnimation(nil) }
            view.addSubview(meter)
            left += 24
        }
        if let levels = row["levels"] as? [Double] {
            let dot = NSView(frame: NSRect(x: left, y: height / 2 - 5, width: 10, height: 10))
            dot.wantsLayer = true
            dot.layer?.cornerRadius = 5
            dot.layer?.backgroundColor = (row["listening"] as? Bool == true ? NSColor.systemRed : NSColor.systemGray).cgColor
            view.addSubview(dot)
            left += 17
            let wave = RecordingWave(frame: NSRect(x: left + 58, y: 9, width: max(0, right - left - 66), height: height - 18))
            wave.levels = levels
            view.addSubview(wave)
            right = left + 54
        }
        let title = row["title"] as? String ?? ""
        let detail = row["detail"] as? String ?? ""
        let width = max(0, right - left - 6)
        let top = height / 2 - (detail.isEmpty ? 9 : 17)
        view.addSubview(label(title, 13, !detail.isEmpty, detail.isEmpty ? .labelColor : accent,
                              NSRect(x: left, y: top, width: width, height: 18)))
        if !detail.isEmpty {
            view.addSubview(label(detail, 12.5, false, .secondaryLabelColor, NSRect(x: left, y: top + 18, width: width, height: 17)))
        }
    }

    func update(_ bytes: Data, _ thumb: Data) {
        guard bytes != data || thumb != jpeg,
              let spec = try? JSONSerialization.jsonObject(with: bytes) as? Row else { return }
        if let c = spec["accent"] as? [Double], c.count == 4 {
            accent = NSColor(srgbRed: c[0]/255, green: c[1]/255, blue: c[2]/255, alpha: c[3]/255)
        }
        data = bytes
        jpeg = thumb
        scrollOffset = scroll?.contentView.bounds.minY ?? 0
        subviews.forEach { $0.removeFromSuperview() }
        if let empty = spec["empty"] as? Row {
            let box = rect(empty)
            let y = box.midY - 30
            let logo = NSImageView(frame: NSRect(x: box.midX - 36, y: y - 96, width: 72, height: 72))
            logo.image = NSApp.applicationIconImage
            logo.imageScaling = .scaleProportionallyUpOrDown
            addSubview(logo)
            for (key, offset, size) in [("title", 0, 24), ("detail", 34, 14), ("hint", 60, 12)] {
                guard let string = empty[key] as? String else { continue }
                let field = label(string, CGFloat(size), key == "title", .secondaryLabelColor,
                                  NSRect(x: box.minX, y: y + CGFloat(offset), width: box.width, height: 30))
                field.alignment = .center
                addSubview(field)
            }
        }
        if let pin = spec["pin"] as? Row {
            let frame = rect(pin).insetBy(dx: 8, dy: 2)
            let view = mount(frame)
            let button = makeButton(pin)
            button.alignment = .left
            button.lineBreakMode = .byTruncatingTail
            button.image = NSImage(systemSymbolName: "pin.fill", accessibilityDescription: nil)
            button.imagePosition = .imageLeading
            button.frame = view.bounds.insetBy(dx: 14, dy: 0)
            view.addSubview(button)
            let segments = pin["segments"] as? [[Double]] ?? []
            let selected = pin["active"] as? Int ?? 0
            for (i, segment) in segments.reversed().enumerated() where segment.count == 2 {
                let extent = NSView(frame: NSRect(x: 6, y: segment[0] - 2, width: 3, height: segment[1] - segment[0]))
                extent.wantsLayer = true
                extent.layer?.backgroundColor = (selected == i ? accent : NSColor.separatorColor).cgColor
                view.addSubview(extent)
            }
        }
        for row in spec["rows"] as? [Row] ?? [] { strip(row) }
        if scroll == nil { lastChoices.removeAll() }
        if let popup = spec["menu"] as? Row, let items = popup["items"] as? [Row] {
            let anchor = rect(popup)
            let list = menu(items)
            let above = popup["above"] as? Bool == true
            let point = NSPoint(x: above ? anchor.minX : anchor.maxX - list.size.width,
                                y: above ? anchor.minY - list.size.height : anchor.maxY)
            let action = click
            action?(-3)
            DispatchQueue.main.async { [weak self] in
                defer { action?(-4) }
                guard let self, self.window != nil, self.data == bytes else { return }
                list.popUp(positioning: nil, at: point, in: self)
            }
        }
    }
}
