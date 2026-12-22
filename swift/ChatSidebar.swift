import AppKit

private typealias SidebarClick = @convention(c) (Int32, UnsafePointer<UInt8>?, Int) -> Void

private struct SidebarFrame: Decodable, Equatable {
    struct Empty: Decodable, Equatable {
        let title, detail: String
        let icon: [UInt8]
    }
    let rect: [CGFloat]
    let title, backTitle, symbol, tip, query, hint, clear: String
    let back, search, focus: Bool
    let text, secondary, fill, accent: [UInt8]
    let top: CGFloat
    let empty: Empty?
}

private func sidebarColor(_ value: [UInt8]) -> NSColor {
    guard value.count == 4 else { return .labelColor }
    return NSColor(srgbRed: CGFloat(value[0]) / 255, green: CGFloat(value[1]) / 255,
                   blue: CGFloat(value[2]) / 255, alpha: CGFloat(value[3]) / 255)
}

private final class ChatSidebar: NSView, NSTextFieldDelegate {
    let title = NSTextField(labelWithString: "")
    let back = NSButton()
    let action = NSButton()
    let search = NSView()
    let field = NSTextField()
    let clear = NSButton()
    let glass = NSImageView()
    let emptyTitle = NSTextField(labelWithString: "")
    let detail = NSTextField(wrappingLabelWithString: "")
    let image = NSImageView()
    var callback: SidebarClick?
    var previous: SidebarFrame?
    var scale: CGFloat = 1
    var lightInset: CGFloat = 0
    var savedIcon: [UInt8]?
    override var isFlipped: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        for item in [back, action, title, search, image, emptyTitle, detail] { addSubview(item) }
        for item in [field, clear, glass] { search.addSubview(item) }
        title.lineBreakMode = .byTruncatingTail
        emptyTitle.alignment = .center
        detail.alignment = .center
        search.wantsLayer = true
        field.identifier = NSUserInterfaceItemIdentifier("chat-search")
        field.delegate = self
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.cell?.usesSingleLineMode = true
        field.cell?.isScrollable = true
        for item in [back, action, clear] {
            item.target = self
            item.action = #selector(clicked(_:))
            item.isBordered = false
            item.imagePosition = .imageOnly
        }
    }
    required init?(coder: NSCoder) { fatalError() }

    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let hit = super.hitTest(point) else { return nil }
        if hit == glass || hit == search { return field }
        return hit == self || hit == title ? nil : hit
    }

    @objc func clicked(_ sender: NSButton) {
        if sender == clear {
            field.stringValue = ""
            window?.makeFirstResponder(field)
            callback?(3, nil, 0)
        } else {
            callback?(sender == back ? 1 : 2, nil, 0)
        }
    }

    func controlTextDidChange(_ obj: Notification) {
        clear.isHidden = field.stringValue.isEmpty
        Array(field.stringValue.utf8).withUnsafeBufferPointer { callback?(3, $0.baseAddress, $0.count) }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy command: Selector) -> Bool {
        switch command {
        case #selector(NSResponder.moveDown(_:)): callback?(4, nil, 0)
        case #selector(NSResponder.moveUp(_:)): callback?(5, nil, 0)
        case #selector(NSResponder.insertNewline(_:)): callback?(6, nil, 0)
        case #selector(NSResponder.cancelOperation(_:)): callback?(7, nil, 0)
        default: return false
        }
        return true
    }

    func update(_ f: SidebarFrame, in host: NSView, scale s: CGFloat) {
        func box(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> NSRect {
            NSRect(x: x*s, y: y*s, width: max(0,w)*s, height: max(0,h)*s)
        }
        let w = f.rect[2], h = f.rect[3]
        var area = box(f.rect[0], f.rect[1], w, h)
        if !host.isFlipped { area.origin.y = host.bounds.height - area.maxY }
        if frame != area { frame = area }
        isHidden = false
        let text = sidebarColor(f.text), secondary = sidebarColor(f.secondary)
        func icon(_ name: String, _ size: CGFloat) -> NSImage? {
            NSImage(systemSymbolName: name, accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: size*s, weight: .regular))
        }
        func button(_ item: NSButton, _ name: String, _ entry: String, _ frame: NSRect) {
            item.isHidden = name.isEmpty
            guard !name.isEmpty else { return }
            item.frame = frame
            item.toolTip = entry
            item.setAccessibilityLabel(entry)
            item.image = icon(name, item == clear ? 12 : 16)
            item.contentTintColor = secondary
        }
        var left: CGFloat = 14
        if let light = window?.standardWindowButton(.zoomButton), !light.isHiddenOrHasHiddenAncestor {
            left = max(left, convert(light.bounds, from: light).maxX / s + 12)
        }
        if !f.focus && f == previous && s == scale && lightInset == left && field.stringValue == f.query { return }
        previous = f
        scale = s
        lightInset = left
        button(back, f.back ? "arrow.left" : "", f.backTitle, box(left, 15, 30, 30))
        if f.back { left += 36 }
        button(action, f.symbol, f.tip, box(w - 44, 15, 30, 30))
        title.font = .systemFont(ofSize: (f.back ? 16 : 20)*s, weight: .bold)
        title.stringValue = f.title
        title.textColor = text
        let th = title.intrinsicContentSize.height / s
        title.frame = box(left, 30 - th/2, w - left - (action.isHidden ? 14 : 50), th)
        search.isHidden = !f.search
        if f.search {
            search.frame = box(14,64,w - 28,34)
            search.layer?.cornerRadius = 17*s
            search.layer?.backgroundColor = sidebarColor(f.fill).cgColor
            glass.frame = box(9,8,18,18)
            glass.image = icon("magnifyingglass", 14)
            glass.contentTintColor = secondary
            field.font = .systemFont(ofSize: 14*s)
            field.textColor = text
            field.placeholderAttributedString = NSAttributedString(string: f.hint, attributes: [.foregroundColor: secondary])
            field.setAccessibilityLabel(f.hint)
            let fh = field.intrinsicContentSize.height / s
            field.frame = box(33,17 - fh/2,w - 94,fh)
            if field.stringValue != f.query { field.stringValue = f.query }
            button(clear, f.query.isEmpty ? "" : "xmark", f.clear, box(w - 60,2,30,30))
            if f.focus { window?.makeFirstResponder(field) }
        }
        for item in [image, emptyTitle, detail] { item.isHidden = f.empty == nil }
        guard let empty = f.empty else { return }
        let mid = max(f.top + 40, (h + f.top)/2)
        if savedIcon != empty.icon {
            savedIcon = empty.icon
            image.image = NSImage(data: Data(empty.icon))
            image.image?.isTemplate = true
        }
        image.contentTintColor = secondary
        image.imageScaling = .scaleProportionallyUpOrDown
        image.frame = box(w/2 - 16,mid - 44,32,32)
        emptyTitle.stringValue = empty.title
        emptyTitle.font = .systemFont(ofSize: 15*s, weight: .semibold)
        emptyTitle.textColor = text
        emptyTitle.frame = box(14,mid - 4,w - 28,20)
        detail.stringValue = empty.detail
        detail.font = .systemFont(ofSize: 13*s)
        detail.textColor = secondary
        detail.frame = box(16,mid + 20,w - 32,68)
    }
}

@_cdecl("fs_chat_sidebar")
func fsChatSidebar(_ view: UnsafeMutableRawPointer, _ ppp: Double, _ bytes: UnsafePointer<UInt8>?,
                   _ len: Int, _ click: @escaping @convention(c) (Int32, UnsafePointer<UInt8>?, Int) -> Void) {
    let host = Unmanaged<NSView>.fromOpaque(view).takeUnretainedValue()
    let existing = host.subviews.first { $0 is ChatSidebar } as? ChatSidebar
    guard let bytes, len > 0, let window = host.window,
          let frame = try? JSONDecoder().decode(SidebarFrame.self, from: Data(bytes: bytes, count: len)),
          frame.rect.count == 4 else {
        existing?.isHidden = true
        existing?.field.stringValue = ""
        existing?.previous = nil
        return
    }
    let sidebar = existing ?? ChatSidebar(frame: .zero)
    if existing == nil { host.addSubview(sidebar) }
    sidebar.callback = click
    sidebar.update(frame, in: host, scale: ppp / window.backingScaleFactor)
}
