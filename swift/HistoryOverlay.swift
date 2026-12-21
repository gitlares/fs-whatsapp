import AppKit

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

private func surface(_ content: NSView) -> NSView {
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

private func roundSurface(_ view: NSView, _ radius: CGFloat) {
    if #available(macOS 26, *), let glass = view as? NSGlassEffectView {
        glass.cornerRadius = radius
    } else { view.layer?.cornerRadius = radius }
}

// In host coordinates so the glass, shortcut hint and toasts don't scroll
// with the document. Leave header and composer events to their existing views.
final class HistoryOverlay: NSView {
    var notify: FSHNotify?
    private let frost = HistoryFrost()
    private let body = TopDown()
    private lazy var glass = surface(body)
    private let name = label(14, .semibold)
    private let subtitle = label(11.5)
    private let avatar = NSView()
    private let initials = label(16, .semibold)
    private let picture = NSImageView()
    private var path = ""
    private let badge = NSImageView()
    private let dots = (0..<3).map { _ in NSView() }
    private let hint = label(11)
    private lazy var close = button("xmark", "Ocultar las sugerencias de atajos", 4)
    private lazy var keys = button("keyboard", "Todos los atajos", 5)
    private var toasts = [NSView]()
    private struct Toast: Equatable { let text: String; let error: Bool }
    private var messages = [Toast]()
    private var toastArea = NSRect.zero
    private var notice: HistoryNotice?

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
        addSubview(hint)
        addSubview(close)
        addSubview(keys)
    }

    required init?(coder: NSCoder) { fatalError() }

    private func button(_ symbol: String, _ name: String, _ tag: Int) -> NSButton {
        historyButton(symbol, name, target: self, action: #selector(pressed(_:)), tag: tag)
    }

    @objc private func pressed(_ sender: NSButton) {
        if sender.tag < 1000 { notify?(Int32(sender.tag), 0) }
        else { notify?(Int32(sender.tag / 1000), Int64(sender.tag % 1000)) }
    }

    func refresh(_ text: HistoryText, scroll: NSScrollView) { frost.refresh(text, scroll: scroll) }

    func apply(_ f: FSHFrame, scale: CGFloat, area: NSRect, scroll: NSScrollView) -> Bool {
        applyChip(f.chip, scale)
        applyHint(f.hint, scale)
        applyToasts(f, scale)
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
        g.size.width = max(g.width, max(ceil(name.intrinsicContentSize.width) + 10, subWidth + dotWidth) + 2 * pad)
        glass.frame = g
        roundSurface(glass, chip.radius * scale)
        body.frame = glass.bounds
        let h = ceil(name.intrinsicContentSize.height)
        let subH = subtitle.isHidden ? 0 : ceil(subtitle.intrinsicContentSize.height)
        let top = (g.height - h - subH) / 2
        name.frame = NSRect(x: pad, y: top, width: g.width - 2 * pad, height: h)
        subtitle.frame = NSRect(x: pad, y: top + h, width: g.width - 2 * pad, height: subH)
        for (i, dot) in dots.enumerated() {
            dot.isHidden = i >= chip.dot_count
            guard !dot.isHidden else { continue }
            let x = pad + (subtitle.isHidden ? name.intrinsicContentSize.width : subtitle.intrinsicContentSize.width)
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

    private func applyToasts(_ f: FSHFrame, _ scale: CGFloat) {
        let values = UnsafeBufferPointer(start: f.toasts, count: f.toast_count)
            .map { Toast(text: $0.text.string, error: $0.error != 0) }
        let area = NSRect(x: 0, y: 0, width: bounds.width - 20 * scale, height: bounds.height - f.toast_bottom * scale)
        guard values != messages || toastArea != area else { return }
        toastArea = area
        messages = values
        toasts.forEach { $0.removeFromSuperview() }
        toasts.removeAll()
        var y = area.maxY
        for (i, item) in values.enumerated().reversed() {
            let field = label(13.5, .medium)
            field.stringValue = item.text
            field.lineBreakMode = .byWordWrapping
            field.maximumNumberOfLines = 0
            field.preferredMaxLayoutWidth = min(max(bounds.width - 150 * scale, 80), 360 * scale)
            let size = field.sizeThatFits(NSSize(width: field.preferredMaxLayoutWidth, height: CGFloat.greatestFiniteMagnitude))
            let w = 52 + ceil(size.width) + (item.error ? 74 : 0)
            let h = max(ceil(size.height), 26) + 20
            let content = NSView()
            let toast = surface(content)
            toast.frame = NSRect(x: area.maxX - w, y: y - h, width: w, height: h)
            roundSurface(toast, 12)
            content.frame = toast.bounds
            let icon = NSImageView(frame: NSRect(x: 14, y: (h - 16) / 2, width: 16, height: 16))
            icon.image = NSImage(systemSymbolName: item.error ? "exclamationmark.circle" : "checkmark.circle",
                                 accessibilityDescription: nil)
            icon.contentTintColor = item.error ? .systemRed : .controlAccentColor
            field.frame = NSRect(x: 38, y: (h - size.height) / 2, width: ceil(size.width), height: size.height)
            content.addSubview(icon)
            content.addSubview(field)
            if item.error {
                let copy = button("doc.on.doc", "Copiar este mensaje", 3000 + i)
                let dismiss = button("xmark", "Descartar", 2000 + i)
                copy.frame = NSRect(x: w - 78, y: (h - 26) / 2, width: 26, height: 26)
                dismiss.frame = NSRect(x: w - 40, y: (h - 26) / 2, width: 26, height: 26)
                content.addSubview(copy)
                content.addSubview(dismiss)
            }
            addSubview(toast)
            toasts.append(toast)
            y -= h + 8
        }
    }
}

// An empty chat and a file drag need no synthetic message or second list.
// All strings are copied before the borrowed frame returns to Rust.
final class HistoryNotice: NSView {
    private let body = TopDown()
    private lazy var card = surface(body)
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
        roundSurface(card, min(h / 2, 22 * scale))
        icon.frame = NSRect(x: w / 2 - 22 * scale, y: 18 * scale,
                            width: 44 * scale, height: 44 * scale)
        let center = h / 2 + (tall ? 26 : 0) * scale
        title.frame = NSRect(x: 12 * scale, y: center - (drop ? 21 : 9) * scale,
                             width: max(0, w - 24 * scale), height: 20 * scale)
        destination.frame = title.frame.offsetBy(dx: 0, dy: 22 * scale)
    }
}
