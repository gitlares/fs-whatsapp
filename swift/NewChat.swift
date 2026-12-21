import AppKit

private final class NewChatButton: NSButton {
    var activate: (@convention(c) () -> Void)?
    var normalInk = NSColor.secondaryLabelColor
    var hoverInk = NSColor.labelColor
    var keyboardFocus = false
    var iconSize: CGFloat = 0
    private var tracking: NSTrackingArea?
    private var hovered = false

    override var acceptsFirstResponder: Bool { false }
    override var mouseDownCanMoveWindow: Bool { false }

    @objc func openChat(_ sender: Any?) { activate?() }

    func updateInk() {
        let color = hovered || keyboardFocus ? hoverInk : normalInk
        if contentTintColor != color { contentTintColor = color }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: .zero, options: [
            .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect
        ], owner: self, userInfo: nil)
        tracking = area
        addTrackingArea(area)
        if let window {
            hovered = bounds.contains(convert(window.mouseLocationOutsideOfEventStream, from: nil))
        }
        updateInk()
    }

    override func mouseEntered(with event: NSEvent) {
        hovered = true
        updateInk()
    }

    override func mouseExited(with event: NSEvent) {
        hovered = false
        updateInk()
    }

    func resizeIcon(pressed: Bool) {
        let side = iconSize * (pressed ? 0.92 : 1)
        image?.size = NSSize(width: side, height: side)
        needsDisplay = true
    }

    override func highlight(_ flag: Bool) {
        super.highlight(flag)
        resizeIcon(pressed: flag)
    }
}

@_cdecl("fs_new_chat")
func fsNewChat(_ view: UnsafeMutableRawPointer, _ layout: UnsafePointer<Double>?,
               _ focused: Bool, _ normal: UnsafePointer<UInt8>?, _ hover: UnsafePointer<UInt8>?,
               _ svg: UnsafePointer<UInt8>?, _ svgLength: Int, _ label: UnsafePointer<UInt8>?,
               _ labelLength: Int, _ activate: @convention(c) () -> Void) -> Bool {
    let host = Unmanaged<NSView>.fromOpaque(view).takeUnretainedValue()
    let existing = host.subviews.first { $0 is NewChatButton } as? NewChatButton
    guard let layout, let window = host.window, let normal, let hover, let svg, let label else {
        existing?.removeFromSuperview()
        return true
    }
    let scale = layout[4] / window.backingScaleFactor
    let side = layout[2] * scale
    var frame = NSRect(x: layout[0] * scale, y: layout[1] * scale, width: side, height: side)
    if !host.isFlipped { frame.origin.y = host.bounds.height - frame.maxY }
    let button: NewChatButton
    if let existing {
        button = existing
        if button.frame != frame { button.frame = frame }
    } else {
        guard let image = NSImage(data: Data(bytes: svg, count: svgLength)), image.isValid else {
            return false
        }
        image.isTemplate = true
        button = NewChatButton(frame: frame)
        button.title = ""
        button.isBordered = false
        button.imagePosition = .imageOnly
        button.imageScaling = .scaleNone
        button.image = image
        button.focusRingType = .none
        button.target = button
        button.action = #selector(NewChatButton.openChat(_:))
        button.activate = activate
        (button.cell as? NSButtonCell)?.highlightsBy = []
        host.addSubview(button)
    }
    if button.iconSize != layout[3] * scale {
        button.iconSize = layout[3] * scale
        button.resizeIcon(pressed: false)
    }
    let name = String(decoding: UnsafeBufferPointer(start: label, count: labelLength), as: UTF8.self)
    if button.toolTip != name {
        button.toolTip = name
        button.setAccessibilityLabel(name)
    }
    func ink(_ bytes: UnsafePointer<UInt8>) -> NSColor {
        NSColor(srgbRed: CGFloat(bytes[0]) / 255, green: CGFloat(bytes[1]) / 255,
                blue: CGFloat(bytes[2]) / 255, alpha: CGFloat(bytes[3]) / 255)
    }
    button.normalInk = ink(normal)
    button.hoverInk = ink(hover)
    button.keyboardFocus = focused
    button.updateInk()
    return true
}
