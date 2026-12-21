import AppKit

/// The secure field owns its text until the user explicitly submits.
/// No clipboard or general-purpose event queue receives the password.
private final class SecureCard: NSView, NSTextFieldDelegate {
    let card = NSView()
    let field = NSSecureTextField()
    let title = NSTextField(labelWithString: "FS Whats")
    let subtitle = NSTextField(labelWithString: "")
    let note = NSTextField(wrappingLabelWithString: "")
    let mark = NSImageView()
    let spinner = NSProgressIndicator()
    let primary = NSButton()
    let secondary = NSButton()
    var wake: (@convention(c) () -> Void)?
    var pending: Int32 = 0
    var mode: Int32 = 0
    var ready = false
    var scale: CGFloat = 1
    override var isFlipped: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        autoresizingMask = [.width, .height]
        wantsLayer = true
        card.wantsLayer = true
        card.layer?.borderWidth = 1
        addSubview(card)
        mark.image = NSApp.applicationIconImage
        mark.imageScaling = .scaleProportionallyUpOrDown
        for label in [title, subtitle, note] { label.alignment = .center }
        note.maximumNumberOfLines = 0
        spinner.style = .spinning
        spinner.controlSize = .small
        for button in [primary, secondary] {
            button.target = self
            button.action = #selector(press(_:))
            button.bezelStyle = .rounded
        }
        field.delegate = self
        field.target = self
        field.action = #selector(press(_:))
        (field.cell as? NSTextFieldCell)?.sendsActionOnEndEditing = false
        for v in [mark, title, subtitle, note, field, spinner, primary, secondary] as [NSView] {
            card.addSubview(v)
        }
    }
    required init?(coder: NSCoder) { nil }

    func controlTextDidChange(_ obj: Notification) {
        primary.isEnabled = ready && !field.stringValue.isEmpty
    }

    @objc private func press(_ sender: NSObject) {
        guard pending == 0 else { return }
        switch mode {
        case 1:
            if sender === secondary { pending = 2 }
            else if primary.isEnabled { pending = 1 }
        case 2:
            pending = sender === primary ? 3 : 4
        default: return
        }
        if pending != 0 { wake?() }
    }

    override func layout() {
        super.layout()
        let s = scale
        let width = max(1, min(460 * s, bounds.width - 24))
        let inner = max(1, width - 64 * s)
        let height = max(1, min(430 * s, bounds.height - 24))
        card.frame = NSRect(x: bounds.midX - width / 2, y: bounds.midY - height / 2,
                            width: width, height: height)
        card.layer?.cornerRadius = 20 * s
        func place(_ v: NSView, _ top: CGFloat, _ h: CGFloat, _ w: CGFloat) {
            v.frame = NSRect(x: (width - w) / 2, y: height - (top + h) * s, width: w, height: h * s)
        }
        place(mark, 28, 64, 64 * s)
        place(title, 102, 34, inner)
        place(subtitle, 142, 22, inner)
        place(note, 178, mode == 2 ? 118 : 46, inner)
        place(field, 232, 28, inner)
        place(primary, 287, 34, inner)
        place(secondary, 340, 36, inner)
        place(spinner, 295, 18, 18 * s)
    }
}

@_cdecl("fs_secure_card")
func fsSecureCard(_ raw: UnsafeMutableRawPointer, _ mode: Int32, _ ready: Bool, _ ppp: Double,
                  _ labels: UnsafePointer<UnsafePointer<CChar>?>, _ colors: UnsafePointer<UInt8>,
                  _ wake: @convention(c) () -> Void, _ target: UnsafeMutableRawPointer,
                  _ submit: @convention(c) (UnsafeMutableRawPointer, UnsafePointer<UInt8>?, Int) -> Void) -> Int32 {
    let root = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let old = root.subviews.first { $0 is SecureCard } as? SecureCard
    guard mode != 0, let window = root.window else {
        old?.field.stringValue = ""
        old?.removeFromSuperview()
        return 0
    }
    let view = old ?? SecureCard(frame: root.bounds)
    if old == nil { root.addSubview(view, positioned: .above, relativeTo: nil) }
    func text(_ i: Int) -> String { labels[i].map { String(cString: $0) } ?? "" }
    func color(_ i: Int) -> NSColor {
        let p = colors.advanced(by: 4 * i)
        return NSColor(srgbRed: CGFloat(p[0]) / 255, green: CGFloat(p[1]) / 255,
                       blue: CGFloat(p[2]) / 255, alpha: 1)
    }
    let changed = mode != view.mode
    let confirming = mode == 2
    let busy = mode > 2
    let event: Int32 = changed ? 0 : view.pending
    view.pending = 0
    view.wake = wake
    view.mode = mode
    view.ready = ready && mode == 1
    let s = ppp / window.backingScaleFactor
    view.scale = s
    view.layer?.backgroundColor = color(0).cgColor
    view.card.layer?.backgroundColor = color(1).cgColor
    view.card.layer?.borderColor = color(6).cgColor
    view.title.textColor = color(2)
    view.title.font = .systemFont(ofSize: 26 * s, weight: .semibold)
    view.subtitle.stringValue = text(confirming ? 5 : 0)
    view.subtitle.textColor = color(2)
    view.subtitle.font = .systemFont(ofSize: 14 * s, weight: .medium)
    view.note.stringValue = text(confirming ? 6 : 1)
    view.note.font = .systemFont(ofSize: 13.5 * s)
    view.note.textColor = color(confirming ? 2 : 3)
    view.field.isHidden = mode != 1
    view.field.placeholderString = text(2)
    view.field.setAccessibilityLabel(text(2))
    view.primary.title = text(confirming ? 7 : 3)
    view.primary.isHidden = busy
    view.primary.isEnabled = confirming || (view.ready && !view.field.stringValue.isEmpty)
    view.primary.keyEquivalent = confirming ? "\u{1b}" : "\r"
    view.primary.keyEquivalentModifierMask = []
    view.secondary.title = text(confirming ? 8 : 4)
    view.secondary.isHidden = busy
    view.secondary.contentTintColor = color(confirming ? 5 : 4)
    view.spinner.isHidden = !busy
    if changed {
        view.field.stringValue = ""
        if busy { view.spinner.startAnimation(nil) }
        else {
            view.spinner.stopAnimation(nil)
            window.makeFirstResponder(confirming ? view.primary : view.field)
        }
    }
    view.needsLayout = true
    if event == 1 && view.ready {
        var password = view.field.stringValue
        view.field.stringValue = ""
        view.primary.isEnabled = false
        password.withUTF8 { submit(target, $0.baseAddress, $0.count) }
    }
    return event
}
