import AppKit

// One transparent view keeps the sidebar material visible between buttons.
// The list owns scrolling and the keyboard tab order. Distances match the
// existing AppKit label row, including the fade where a chip is clipped.
func ink(_ value: UInt32) -> NSColor {
    func channel(_ shift: Int) -> CGFloat { CGFloat((value >> shift) & 255) / 255 }
    return NSColor(srgbRed: channel(24), green: channel(16), blue: channel(8), alpha: channel(0))
}

private final class FilterButton: NSAccessibilityElement {
    weak var row: FilterView?
    var index = 0
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }
    override func accessibilityParent() -> Any? { row }
    override func accessibilityLabel() -> String? { row?.chip(index)?.access }
    override func isAccessibilitySelected() -> Bool { row?.chip(index)?.selected ?? false }
    override func accessibilityFrame() -> NSRect {
        guard let row, let window = row.window, let rect = row.rect(index) else { return .zero }
        let visible = rect.intersection(row.bounds)
        guard !visible.isEmpty else { return .zero }
        return window.convertToScreen(row.convert(visible, to: nil))
    }
    override func accessibilityPerformPress() -> Bool {
        guard let row, !row.isHidden, let chip = row.chip(index) else { return false }
        row.activate(chip)
        return true
    }
}

private final class FilterView: NSView, NSViewToolTipOwner {
    private var snapshot: FilterRowSnapshot?
    private var scale: CGFloat = 1
    private var boxes: [CGRect] = []
    private var offset: CGFloat = 0
    private var cursor = 0
    private var contentWidth: CGFloat { boxes.last?.maxX ?? 0 }

    private func measure(_ data: FilterRowSnapshot) {
        let nameFont = NSFont.systemFont(ofSize: 12.5, weight: .medium)
        let countFont = NSFont.systemFont(ofSize: 11.5)
        var x: CGFloat = 0
        boxes = data.chips.map { chip in
            var w: CGFloat = 18 + (chip.name as NSString).size(withAttributes: [.font: nameFont]).width
            if chip.dot != nil { w += 13 }
            if !chip.count.isEmpty { w += 5 + (chip.count as NSString).size(withAttributes: [.font: countFont]).width }
            let box = CGRect(x: x, y: 0, width: chip.manage ? 28 : ceil(w), height: 28)
            x = box.maxX + 4
            return box
        }
        offset = min(offset, max(0, contentWidth - data.width))
        cursor = min(cursor, max(0, boxes.count - 1))
    }

    override var acceptsFirstResponder: Bool { true }
    override func becomeFirstResponder() -> Bool {
        needsDisplay = true
        return true
    }
    override func resignFirstResponder() -> Bool {
        needsDisplay = true
        return true
    }
    override func keyDown(with event: NSEvent) {
        guard let data = snapshot, !boxes.isEmpty else { super.keyDown(with: event); return }
        switch event.keyCode {
        case 123: cursor = max(0, cursor - 1)
        case 124: cursor = min(boxes.count - 1, cursor + 1)
        case 36, 49, 76: activate(data.chips[cursor]); return
        case 48:
            if event.modifierFlags.contains(.shift) { window?.selectPreviousKeyView(self) }
            else { window?.selectNextKeyView(self) }
            return
        default: super.keyDown(with: event); return
        }
        let box = boxes[cursor]
        adjustOffset(min(box.minX, max(box.maxX - data.width, offset)))
        needsDisplay = true
    }

    private func adjustOffset(_ value: CGFloat) {
        guard let data = snapshot else { return }
        offset = min(max(0, value), max(0, contentWidth - data.width))
        track()
        updateToolTips(data)
        window?.invalidateCursorRects(for: self)
        needsDisplay = true
    }
    override func scrollWheel(with event: NSEvent) {
        let dx = event.scrollingDeltaX, dy = event.scrollingDeltaY
        let delta = abs(dx) > abs(dy) ? dx : dy
        adjustOffset(offset - delta * (event.hasPreciseScrollingDeltas ? 1 : 12) / scale)
    }

    override func rightMouseDown(with event: NSEvent) {
        guard !isLabelRow, let i = index(at: convert(event.locationInWindow, from: nil)),
              let c = chip(i), !c.tooltip.isEmpty else { return }
        let menu = NSMenu()
        menu.addItem(withTitle: c.tooltip, action: #selector(channelMenu), keyEquivalent: "").target = self
        NSMenu.popUpContextMenu(menu, with: event, for: self)
    }
    @objc private func channelMenu() { filterRowSelect(id: "channel-menu") }

    private var buttons: [FilterButton] = []
    private var hovered: Int? {
        didSet { if hovered != oldValue { needsDisplay = true } }
    }
    private var pressed: String?
    var isLabelRow = false
    private var plusMask: CGImage?
    private var maskPixels: CGFloat = 0

    func activate(_ chip: FilterChip) {
        if isLabelRow {
            labelRowSelect(id: chip.manage ? nil : chip.id)
        } else {
            filterRowSelect(id: chip.id)
        }
    }

    func hide() {
        isHidden = true
        pressed = nil
        hovered = nil
        removeAllToolTips()
    }

    override var isFlipped: Bool { true }
    override var isOpaque: Bool { false }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func isAccessibilityElement() -> Bool { false }
    override func accessibilityChildren() -> [Any]? { buttons }

    func update(_ data: FilterRowSnapshot, in host: NSView, backing: CGFloat) {
        scale = data.pixelsPerPoint / backing
        var area = CGRect(x: data.x * scale, y: data.y * scale,
                          width: data.width * scale, height: data.height * scale)
        if !host.isFlipped { area.origin.y = host.bounds.height - area.maxY }
        measure(data)
        snapshot = data
        if area != frame { frame = area }
        isHidden = data.hidden
        if isHidden { hide() }
        updateToolTips(data)
        if buttons.count != data.chips.count {
            buttons = data.chips.indices.map { i in
                let button = FilterButton()
                button.row = self
                button.index = i
                return button
            }
        }
        track()
        window?.invalidateCursorRects(for: self)
        needsDisplay = true
        NSAccessibility.post(element: self, notification: .layoutChanged)
    }

    private func updateToolTips(_ data: FilterRowSnapshot) {
        if isLabelRow && !isHidden {
            removeAllToolTips()
            for (i, chip) in data.chips.enumerated() where !chip.tooltip.isEmpty {
                if let visible = rect(i)?.intersection(bounds), !visible.isEmpty {
                    addToolTip(visible, owner: self, userData: nil)
                }
            }
        }
    }

    func view(_ view: NSView, stringForToolTip tag: NSView.ToolTipTag, point: NSPoint,
              userData data: UnsafeMutableRawPointer?) -> String {
        guard let i = index(at: point) else { return "" }
        return chip(i)?.tooltip ?? ""
    }

    func chip(_ i: Int) -> FilterChip? {
        guard let data = snapshot, data.chips.indices.contains(i) else { return nil }
        return data.chips[i]
    }

    func rect(_ i: Int) -> CGRect? {
        guard boxes.indices.contains(i) else { return nil }
        return boxes[i].offsetBy(dx: -offset, dy: 0).applying(CGAffineTransform(scaleX: scale, y: scale))
    }

    private func index(at point: CGPoint) -> Int? {
        guard !isHidden, bounds.contains(point) else { return nil }
        return snapshot?.chips.indices.first { rect($0)?.contains(point) == true }
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        if NSApp.currentEvent?.type == .scrollWheel { return super.hitTest(point) }
        return index(at: convert(point, from: superview)) == nil ? nil : self
    }

    override func resetCursorRects() {
        for i in buttons.indices {
            if let visible = rect(i)?.intersection(bounds), !visible.isEmpty {
                addCursorRect(visible, cursor: .pointingHand)
            }
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [
            .mouseEnteredAndExited, .mouseMoved, .activeInActiveApp, .inVisibleRect
        ], owner: self))
        track()
    }

    private func track() {
        hovered = window.flatMap { index(at: convert($0.mouseLocationOutsideOfEventStream, from: nil)) }
    }

    override func mouseMoved(with event: NSEvent) { track() }
    override func mouseEntered(with event: NSEvent) { track() }
    override func mouseExited(with event: NSEvent) { hovered = nil; pressed = nil }
    override func mouseDown(with event: NSEvent) {
        pressed = index(at: convert(event.locationInWindow, from: nil)).flatMap { chip($0)?.id }
    }
    override func mouseDragged(with event: NSEvent) { track() }
    override func mouseUp(with event: NSEvent) {
        defer { pressed = nil }
        if let pressed, let i = index(at: convert(event.locationInWindow, from: nil)),
           let chip = chip(i), chip.id == pressed {
            activate(chip)
        }
    }

    // Only the manage button uses a glyph. Keep one mask at the current scale.
    private func drawPlus(_ cg: CGContext, box: CGRect, icon: Data, scale: CGFloat, color: UInt32) {
        let side: CGFloat = 15
        let pixels = ceil(side * scale)
        if pixels != maskPixels {
            var rect = CGRect(x: 0, y: 0, width: pixels, height: pixels)
            plusMask = NSImage(data: icon)?.cgImage(forProposedRect: &rect, context: nil, hints: nil)
            maskPixels = pixels
        }
        guard let plusMask else { return }
        cg.saveGState()
        cg.translateBy(x: box.midX - side / 2, y: box.midY + side / 2)
        cg.scaleBy(x: 1, y: -1)
        let rect = CGRect(x: 0, y: 0, width: side, height: side)
        cg.clip(to: rect, mask: plusMask)
        cg.setFillColor(ink(color).cgColor)
        cg.fill(rect)
        cg.restoreGState()
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let data = snapshot, let cg = NSGraphicsContext.current?.cgContext else { return }
        cg.saveGState()
        defer { cg.restoreGState() }
        cg.clip(to: bounds)
        cg.scaleBy(x: scale, y: scale)
        let fadeLeft = offset > 0 ? data.fadeLeft : 0
        let fadeRight = offset + data.width < contentWidth ? data.fadeRight : 0
        let fading = fadeLeft > 0 || fadeRight > 0
        if fading { cg.beginTransparencyLayer(auxiliaryInfo: nil) }
        let nameFont = NSFont.systemFont(ofSize: 12.5, weight: .medium)
        let countFont = NSFont.systemFont(ofSize: 11.5, weight: .regular)
        for (i, c) in data.chips.enumerated() {
            let box = boxes[i].offsetBy(dx: -offset, dy: 0)
            let focused = (window?.firstResponder === self && i == cursor) || c.focused
            if c.manage {
                drawPlus(cg, box: box, icon: c.icon, scale: data.pixelsPerPoint,
                         color: focused || i == hovered ? data.text : data.secondary)
                continue
            }
            func pill(_ r: CGRect) -> CGPath {
                CGPath(roundedRect: r, cornerWidth: r.height / 2, cornerHeight: r.height / 2, transform: nil)
            }
            if c.selected || focused || i == hovered {
                cg.setFillColor(ink(c.selected ? data.selectedFill : data.hoverFill).cgColor)
                cg.addPath(pill(box))
                cg.fillPath()
            }
            if !c.selected {
                cg.setStrokeColor(ink(data.edge).cgColor)
                cg.setLineWidth(1)
                cg.addPath(pill(box.insetBy(dx: 0.5, dy: 0.5)))
                cg.strokePath()
            }
            let color = ink(c.selected ? data.accent : data.secondary)
            func drawText(_ value: NSString, _ font: NSFont, x: CGFloat) -> CGFloat {
                let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
                let size = value.size(withAttributes: attributes)
                value.draw(at: CGPoint(x: x, y: box.midY - size.height / 2), withAttributes: attributes)
                return x + size.width
            }
            var x = box.minX + 9
            if let dot = c.dot {
                cg.setFillColor(ink(dot).cgColor)
                cg.fillEllipse(in: CGRect(x: x, y: box.midY - 4, width: 8, height: 8))
                x += 13
            }
            let end = drawText(c.name as NSString, nameFont, x: x)
            if !c.count.isEmpty { _ = drawText(c.count as NSString, countFont, x: end + 5) }
        }
        if fading {
            if let gradient = CGGradient(colorSpace: CGColorSpaceCreateDeviceGray(),
                                         colorComponents: [1, 0, 1, 1], locations: nil, count: 2) {
                cg.setBlendMode(.destinationOut)
                func fade(from: CGFloat, to: CGFloat) {
                    guard from != to else { return }
                    cg.saveGState()
                    cg.clip(to: CGRect(x: min(from, to), y: 0, width: abs(to - from), height: data.height))
                    cg.drawLinearGradient(gradient, start: CGPoint(x: from, y: 0),
                                           end: CGPoint(x: to, y: 0), options: [])
                    cg.restoreGState()
                }
                fade(from: data.width - fadeRight, to: data.width)
                fade(from: fadeLeft, to: 0)
            }
            cg.endTransparencyLayer()
        }
    }
}

// The window retains its child view. UniFFI only calls this host on the
// AppKit thread and drops the view when the shell closes.
final class SwiftFilterRow: FilterRowHost, @unchecked Sendable {
    private weak var row: FilterView?
    private let labels: Bool

    init(labels: Bool) { self.labels = labels }

    func present(window: UInt64, snapshot: FilterRowSnapshot) -> Bool {
        guard let bits = UInt(exactly: window), let p = UnsafeRawPointer(bitPattern: bits) else { return false }
        let host = Unmanaged<NSView>.fromOpaque(p).takeUnretainedValue()
        guard let window = host.window else { remove(); return false }
        let view: FilterView
        if let row, row.superview === host {
            view = row
        } else {
            remove()
            view = FilterView(frame: .zero)
            view.isLabelRow = labels
            view.clipsToBounds = true
            host.addSubview(view)
            row = view
        }
        view.update(snapshot, in: host, backing: window.backingScaleFactor)
        return true
    }

    func hide() { row?.hide() }
    func remove() { row?.removeFromSuperview(); row = nil }

    // Called only for --demo-shot. Match the existing compositor's premultiplied RGBA.
    func capture() -> FilterBitmap? {
        guard let row, !row.isHidden, let parent = row.superview, let window = row.window,
              let rep = row.bitmapImageRepForCachingDisplay(in: row.bounds) else { return nil }
        row.cacheDisplay(in: row.bounds, to: rep)
        let w = rep.pixelsWide, h = rep.pixelsHigh
        guard let image = rep.cgImage, let cg = CGContext(data: nil, width: w, height: h,
            bitsPerComponent: 8, bytesPerRow: w * 4, space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue)
        else { return nil }
        cg.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
        guard let bytes = cg.data else { return nil }
        let top = parent.isFlipped ? row.frame.minY : parent.bounds.height - row.frame.maxY
        let scale = window.backingScaleFactor
        return FilterBitmap(x: Int32((row.frame.minX * scale).rounded()), y: Int32((top * scale).rounded()),
                            width: UInt32(w), height: UInt32(h), rgba: Data(bytes: bytes, count: w * h * 4))
    }
}
