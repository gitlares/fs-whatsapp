import AppKit

var conversationChipClick: ((Int32) -> Void)?

func historyRect(_ rect: (Double, Double, Double, Double), _ scale: CGFloat) -> NSRect {
    NSRect(x: rect.0 * scale, y: rect.1 * scale, width: rect.2 * scale, height: rect.3 * scale)
}

func historyButton(_ symbol: String, _ name: String, target: AnyObject, action: Selector, tag: Int) -> NSButton {
    let image = NSImage(systemSymbolName: symbol, accessibilityDescription: name) ?? NSImage()
    let button = NSButton(image: image, target: target, action: action)
    button.isBordered = false
    button.tag = tag
    button.toolTip = name
    return button
}

private func label(_ size: CGFloat, _ weight: NSFont.Weight = .regular) -> NSTextField {
    let field = NSTextField(labelWithString: "")
    field.font = .systemFont(ofSize: size, weight: weight)
    field.lineBreakMode = .byTruncatingTail
    field.maximumNumberOfLines = 1
    return field
}

private final class TopDown: NSView {
    override var isFlipped: Bool { true }
}

func historyGlassSurface(_ content: NSView) -> NSView {
    if #available(macOS 26, *) {
        let glass = NSGlassEffectView()
        glass.contentView = content
        return glass
    }
    let material = NSVisualEffectView()
    material.blendingMode = .withinWindow
    material.material = .popover
    material.wantsLayer = true
    material.layer?.masksToBounds = true
    material.addSubview(content)
    return material
}

func roundHistoryGlass(_ view: NSView, _ radius: CGFloat) {
    if #available(macOS 26, *), let glass = view as? NSGlassEffectView {
        glass.cornerRadius = radius
    } else { view.layer?.cornerRadius = radius }
}

// In host coordinates so the glass and shortcut hint don't scroll
// with the document. Leave header and composer events to their existing views.
final class HistoryOverlay: NSView {
    var notify: FSHNotify?
    private let frost = HistoryFrost()
    private let body = TopDown()
    private lazy var glass = historyGlassSurface(body)
    private let name = label(14, .semibold)
    private let subtitle = label(11.5)
    private let avatar = NSView()
    private let initials = label(16, .semibold)
    private let picture = NSImageView()
    private var path = ""
    private let badge = NSImageView()
    private let dots = (0..<3).map { _ in NSView() }
    private let hint = label(11)
    private lazy var showInfo = button("", "Información del chat", -1)
    private lazy var labels = button("", "Etiquetas", -2)
    private lazy var close = button("xmark", "Ocultar las sugerencias de atajos", 4)
    private lazy var keys = button("keyboard", "Todos los atajos", 5)
    private var notice: HistoryNotice?
    private let newestBody = TopDown()
    private lazy var newestGlass = historyGlassSurface(newestBody)
    private lazy var newest = button("arrow.down", "", 44)
    private let unread = label(11, .semibold)
    private var away = false

    func setFont(_ fonts: HistoryFonts) {
        name.font = fonts.font(ofSize: 14, weight: .semibold)
        subtitle.font = fonts.font(ofSize: 11.5)
        initials.font = fonts.font(ofSize: 16, weight: .semibold)
        hint.font = fonts.font(ofSize: 11)
    }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? {
        let target = super.hitTest(point)
        return target is NSButton ? target : nil
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        frost.attach(to: self)
        #if FS_WHATS_DEMO
        if #available(macOS 26, *),
           ProcessInfo.processInfo.environment["FS_WHATS_NATIVE_HISTORY_SPIKE_GLASS"] == "clear" {
            (glass as? NSGlassEffectView)?.style = .clear
        }
        #endif
        addSubview(glass)
        body.addSubview(name)
        body.addSubview(subtitle)
        for dot in dots {
            dot.wantsLayer = true
            body.addSubview(dot)
        }
        avatar.wantsLayer = true
        avatar.layer?.masksToBounds = true
        initials.alignment = .center
        picture.imageScaling = .scaleProportionallyUpOrDown
        avatar.addSubview(initials)
        avatar.addSubview(picture)
        addSubview(avatar)
        badge.wantsLayer = true
        badge.image = NSImage(systemSymbolName: "timer", accessibilityDescription: "Mensajes temporales")
        badge.symbolConfiguration = .init(pointSize: 9, weight: .bold)
        badge.contentTintColor = .secondaryLabelColor
        addSubview(badge)
        addSubview(showInfo)
        addSubview(labels)
        addSubview(hint)
        addSubview(close)
        addSubview(keys)
        newest.symbolConfiguration = .init(pointSize: 16, weight: .medium)
        newestBody.addSubview(newest)
        newestGlass.isHidden = true
        addSubview(newestGlass)
        unread.alignment = .center
        unread.textColor = .white
        unread.wantsLayer = true
        unread.layer?.masksToBounds = true
        unread.isHidden = true
        addSubview(unread)
    }

    /// The way back to the newest message, while the reader is well above it.
    func showNewest(_ show: Bool) {
        guard show != away else { return }
        away = show
        newestGlass.isHidden = !show
        unread.isHidden = !show || unread.stringValue.isEmpty
        guard show, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return }
        for view in [newestGlass, unread] {
            view.alphaValue = 0
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.15
                view.animator().alphaValue = 1
            }
        }
    }

    private func applyNewest(_ f: FSHFrame, _ scale: CGFloat, _ area: NSRect) {
        let side = 40 * scale
        newestGlass.frame = NSRect(x: area.maxX - side - 18 * scale,
                                   y: area.maxY - f.inset_bottom * scale - side - 12 * scale, width: side, height: side)
        newestBody.frame = newestGlass.bounds
        newest.frame = newestBody.bounds
        roundHistoryGlass(newestGlass, side / 2)
        newest.contentTintColor = historyColor(f.text)
        let name = f.newest.string
        if newest.toolTip != name {
            newest.toolTip = name
            newest.setAccessibilityLabel(name)
        }
        unread.stringValue = f.unread == 0 ? "" : f.unread > 99 ? "99+" : String(f.unread)
        unread.isHidden = !away || unread.stringValue.isEmpty
        unread.layer?.backgroundColor = historyColor(f.mention).cgColor
        let height = ceil(unread.intrinsicContentSize.height) + 2
        let width = max(height, ceil(unread.intrinsicContentSize.width) + 8)
        unread.layer?.cornerRadius = height / 2
        unread.frame = NSRect(x: newestGlass.frame.maxX - width + 4, y: newestGlass.frame.minY - 6,
                              width: width, height: height)
    }

    required init?(coder: NSCoder) { fatalError() }

    private func button(_ symbol: String, _ name: String, _ tag: Int) -> NSButton {
        historyButton(symbol, name, target: self, action: #selector(pressed(_:)), tag: tag)
    }

    @objc private func pressed(_ sender: NSButton) {
        if sender.tag < 0 { conversationChipClick?(Int32(sender.tag)); return }
        notify?(Int32(sender.tag), 0)
    }

    func releaseBuffers() { frost.releaseBuffers() }

    func refresh(_ text: HistoryText, scroll: NSScrollView, preview: NSRect?) {
        frost.refresh(text, scroll: scroll, preview: preview)
    }

    func apply(_ f: FSHFrame, scale: CGFloat, area: NSRect, scroll: NSScrollView) -> Bool {
        applyChip(f.chip, scale)
        applyHint(f.hint, scale)
        applyNewest(f, scale, area)
        if f.hidden == 0 && (f.drop_title.len > 0 || f.status.len > 0) {
            let view = notice ?? HistoryNotice()
            if notice == nil {
                addSubview(view)
                notice = view
            }
            view.apply(f, area: area, scale: scale)
        } else if let notice {
            notice.removeFromSuperview()
            self.notice = nil
        }
        return frost.apply(f, scale: scale, area: area, scroll: scroll)
    }

    private func applyChip(_ chip: FSHChip, _ scale: CGFloat) {
        glass.isHidden = chip.shown == 0
        showInfo.isHidden = glass.isHidden
        labels.isHidden = glass.isHidden || chip.dot_count == 0
        avatar.isHidden = glass.isHidden
        badge.isHidden = glass.isHidden || chip.badge == 0
        guard chip.shown != 0 else { return }
        var g = historyRect(chip.glass, scale)
        let a = historyRect(chip.avatar, scale)
        name.stringValue = chip.title.string
        subtitle.stringValue = chip.subtitle.string
        name.textColor = historyColor(chip.text)
        subtitle.textColor = historyColor(chip.sub)
        subtitle.isHidden = chip.subtitle.len == 0
        let pad = 14 * scale
        let dotSize = 7 * scale
        let dotWidth = chip.dot_count == 0 ? 0 : 6 + CGFloat(chip.dot_count) * (dotSize + 3)
        let subWidth = subtitle.isHidden ? 0 : ceil(subtitle.intrinsicContentSize.width) + 10
        g.size.width = min(g.width, max(ceil(name.intrinsicContentSize.width) + 10, subWidth + dotWidth) + 2 * pad)
        showInfo.frame = a.union(g)
        showInfo.setAccessibilityLabel(chip.title.string)
        labels.setAccessibilityLabel("Etiquetas")
        glass.frame = g
        roundHistoryGlass(glass, chip.radius * scale)
        body.frame = glass.bounds
        let h = ceil(name.intrinsicContentSize.height)
        let subH = subtitle.isHidden ? 0 : ceil(subtitle.intrinsicContentSize.height)
        let top = (g.height - h - subH) / 2
        name.frame = NSRect(x: pad, y: top, width: g.width - 2 * pad, height: h)
        subtitle.frame = NSRect(x: pad, y: top + h, width: max(0, g.width - 2 * pad - dotWidth), height: subH)
        for (i, dot) in dots.enumerated() {
            dot.isHidden = i >= chip.dot_count
            guard !dot.isHidden else { continue }
            let x = pad + min(max(0, g.width - 2 * pad - dotWidth), subtitle.isHidden ? name.intrinsicContentSize.width : subtitle.intrinsicContentSize.width)
            labels.frame = NSRect(x: g.minX + x, y: g.minY, width: dotWidth, height: g.height)
            let y = subtitle.isHidden ? name.frame.midY : subtitle.frame.midY
            dot.frame = NSRect(x: x + 6 + CGFloat(i) * (dotSize + 3), y: y - dotSize / 2,
                               width: dotSize, height: dotSize)
            dot.layer?.cornerRadius = dotSize / 2
            dot.layer?.backgroundColor = historyColor([chip.dots.0, chip.dots.1, chip.dots.2][i]).cgColor
        }
        avatar.frame = a
        avatar.layer?.cornerRadius = a.width / 2
        avatar.layer?.backgroundColor = historyColor(chip.fill).cgColor
        picture.frame = avatar.bounds
        if path != chip.picture.string {
            path = chip.picture.string
            picture.image = path.isEmpty ? nil : NSImage(contentsOfFile: path)
        }
        initials.stringValue = chip.initials.string.uppercased()
        initials.isHidden = picture.image != nil
        initials.textColor = historyColor(chip.on_avatar)
        initials.frame = NSRect(x: 0, y: (a.height - 20) / 2, width: a.width, height: 20)
        let size = 16 * scale
        badge.frame = NSRect(x: a.maxX - size + 2, y: a.maxY - size + 2, width: size, height: size)
        badge.layer?.cornerRadius = size / 2
        badge.layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
    }

    private func applyHint(_ k: FSHHint, _ scale: CGFloat) {
        hint.isHidden = k.shown == 0
        close.isHidden = hint.isHidden
        keys.isHidden = hint.isHidden
        guard k.shown != 0 else { return }
        close.frame = historyRect(k.close, scale)
        keys.frame = historyRect(k.keys, scale)
        close.contentTintColor = historyColor(k.color)
        keys.contentTintColor = close.contentTintColor
        hint.stringValue = k.text.string
        hint.textColor = close.contentTintColor
        let height = ceil(hint.intrinsicContentSize.height)
        hint.frame = NSRect(x: close.frame.maxX + 6, y: historyRect(k.row, scale).midY - height / 2,
                            width: max(0, keys.frame.minX - close.frame.maxX - 12), height: height)
    }
}

// An empty chat and a file drag need no synthetic message or second list.
// All strings are copied before the borrowed frame returns to Rust.
final class HistoryNotice: NSView {
    private let body = TopDown()
    private lazy var card = historyGlassSurface(body)
    private let icon = NSImageView()
    private let title = label(15, .semibold)
    private let destination = label(13)
    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        addSubview(card)
        icon.image = NSImage(systemSymbolName: "arrow.down.circle", accessibilityDescription: nil)
        icon.imageScaling = .scaleProportionallyUpOrDown
        body.addSubview(icon)
        for field in [title, destination] {
            field.alignment = .center
            body.addSubview(field)
        }
    }

    required init?(coder: NSCoder) { fatalError() }

    func apply(_ f: FSHFrame, area: NSRect, scale: CGFloat) {
        let drop = f.drop_title.len > 0
        let accent = historyColor(f.mention)
        frame = area.insetBy(dx: 4 * scale, dy: 4 * scale)
        layer?.cornerRadius = 20 * scale
        layer?.borderColor = accent.withAlphaComponent(0.65).cgColor
        layer?.borderWidth = drop ? 1.5 * scale : 0
        layer?.backgroundColor = drop ? accent.withAlphaComponent(0.055).cgColor : nil
        let tall = drop && bounds.height >= 152 * scale
        title.stringValue = drop ? f.drop_title.string : f.status.string
        title.font = .systemFont(ofSize: (drop ? 15 : 12.5) * scale,
                                 weight: drop ? .semibold : .medium)
        title.textColor = historyColor(drop ? f.text : f.dim)
        destination.stringValue = f.drop_chat.string
        destination.textColor = historyColor(f.dim)
        destination.font = .systemFont(ofSize: 13 * scale)
        destination.isHidden = !drop
        icon.isHidden = !tall
        icon.contentTintColor = accent
        let w = min(max(0, bounds.width - 16 * scale),
                    drop ? 256 * scale : ceil(title.intrinsicContentSize.width) + 28 * scale)
        let h = (tall ? 132 : drop ? 68 : 32) * scale
        let y = drop ? bounds.midY - h / 2 : (f.inset_top + 24) * scale
        card.frame = NSRect(x: bounds.midX - w / 2, y: y, width: w, height: h)
        body.frame = card.bounds
        roundHistoryGlass(card, min(h / 2, 22 * scale))
        icon.frame = NSRect(x: w / 2 - 22 * scale, y: 18 * scale,
                            width: 44 * scale, height: 44 * scale)
        let center = h / 2 + (tall ? 26 : 0) * scale
        title.frame = NSRect(x: 12 * scale, y: center - (drop ? 21 : 9) * scale,
                             width: max(0, w - 24 * scale), height: 20 * scale)
        destination.frame = title.frame.offsetBy(dx: 0, dy: 22 * scale)
    }
}
