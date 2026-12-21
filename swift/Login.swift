import AppKit

private struct LinkSnapshot: Decodable {
    struct Button: Decodable {
        let tag: Int
        let label: String
    }
    let title, detail, code, busy, disclaimer: String
    let steps: [String]
    let buttons: [Button]
    let colors: [UInt32]
    let switcher: String?
    let inset, scale: CGFloat
    let disabled, error: Bool
}

// Use whole device pixels per QR module, including the white quiet zone.
private final class PairingBitmap: NSView {
    var image: CGImage?
    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        guard let image, let ctx = NSGraphicsContext.current?.cgContext else { return }
        let rect = convertToBacking(bounds)
        let count = CGFloat(image.width)
        let side = floor(min(rect.width, rect.height) / count) * count
        guard side > 0 else { return }
        let box = convertFromBacking(NSRect(x: round(rect.midX - side / 2), y: round(rect.midY - side / 2),
                                           width: side, height: side))
        ctx.interpolationQuality = .none
        ctx.setShouldAntialias(false)
        ctx.translateBy(x: box.minX, y: box.maxY)
        ctx.scaleBy(x: 1, y: -1)
        ctx.draw(image, in: CGRect(origin: .zero, size: box.size))
    }
}

private class FlippedLoginView: NSView {
    override var isFlipped: Bool { true }
}

private final class LinkCard: FlippedLoginView {
    static weak var active: LinkCard?
    private let scroll = NSScrollView()
    private let body = FlippedLoginView()
    private let card = FlippedLoginView()
    private var callback: (@convention(c) (Int32) -> Void)?
    override var mouseDownCanMoveWindow: Bool { true }

    @objc private func choose(_ sender: NSButton) {
        callback?(Int32(sender.tag))
    }

    override func layout() {
        super.layout()
        scroll.frame = bounds
        let size = NSSize(width: max(bounds.width, card.frame.width + 24),
                          height: max(bounds.height, card.frame.height + 24))
        body.setFrameSize(size)
        card.setFrameOrigin(NSPoint(x: round((size.width - card.frame.width)/2),
                                    y: round((size.height - card.frame.height)/2)))
    }

    func setup(_ data: LinkSnapshot, pixels: Data, logo: Data, scale: CGFloat,
               action: @escaping @convention(c) (Int32) -> Void) {
        callback = action
        let colors = data.colors.map(ink)
        wantsLayer = true
        layer?.backgroundColor = colors[0].cgColor
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        scroll.documentView = body
        addSubview(scroll)
        body.addSubview(card)
        card.wantsLayer = true
        card.layer?.backgroundColor = colors[1].cgColor
        card.layer?.borderColor = colors[6].cgColor
        card.layer?.borderWidth = 1
        card.layer?.cornerRadius = 20
        card.layer?.shadowRadius = 18
        card.layer?.shadowOpacity = 0.1
        var y: CGFloat = 32

        func put(_ view: NSView, width: CGFloat, height: CGFloat) {
            view.frame = NSRect(x: (460-width)/2, y: y, width: width, height: height)
            card.addSubview(view)
            y += height + 8
        }
        func text(_ value: String, _ size: CGFloat, color: Int = 2, bold: Bool = false, left: Bool = false) {
            guard !value.isEmpty else { return }
            let field = NSTextField(wrappingLabelWithString: value)
            field.font = .systemFont(ofSize: size, weight: bold ? .semibold : .regular)
            field.textColor = colors[color]
            field.alignment = left ? .left : .center
            field.preferredMaxLayoutWidth = 396
            put(field, width: 396, height: ceil(field.fittingSize.height))
        }

        let icon = NSImageView()
        icon.image = NSImage(data: logo)
        icon.imageScaling = .scaleProportionallyUpOrDown
        put(icon, width: 64, height: 64)
        y += 4
        text("FS Whats", 26, bold: true)
        text("Fuking Simple WhatsApp", 13, color: 3)
        y += 16
        if data.error {
            let warning = NSImageView()
            warning.image = NSImage(systemSymbolName: "exclamationmark.circle", accessibilityDescription: nil)
            warning.contentTintColor = colors[5]
            put(warning, width: 28, height: 28)
        }
        text(data.title, 16, bold: true)
        text(data.detail, 13.5, color: data.error ? 5 : 3)
        if !data.busy.isEmpty {
            let spinner = NSProgressIndicator()
            spinner.style = .spinning
            spinner.controlSize = .small
            spinner.startAnimation(nil)
            put(spinner, width: 18, height: 18)
            text(data.busy, 14)
        }
        if !pixels.isEmpty, let provider = CGDataProvider(data: pixels as CFData) {
            let n = Int(sqrt(Double(pixels.count)))
            let qr = PairingBitmap()
            qr.image = CGImage(width: n, height: n, bitsPerComponent: 8, bitsPerPixel: 8, bytesPerRow: n,
                               space: CGColorSpaceCreateDeviceGray(), bitmapInfo: [], provider: provider,
                               decode: nil, shouldInterpolate: false, intent: .defaultIntent)
            qr.setAccessibilityElement(true)
            qr.setAccessibilityRole(.image)
            qr.setAccessibilityLabel(data.title)
            put(qr, width: 260, height: 260)
        }
        text(data.code, 30, bold: true)
        y += 4
        for (i, step) in data.steps.enumerated() { text("\(i+1). \(step)", 13, color: 3, left: true) }
        y += 10
        for choice in data.buttons {
            let button = NSButton(title: choice.label, target: self, action: #selector(choose(_:)))
            button.tag = choice.tag
            button.isEnabled = !data.disabled
            button.bezelStyle = .rounded
            if choice.tag == 4 || choice.tag == 6 || choice.tag == 7 {
                button.isBordered = false
                button.contentTintColor = choice.tag == 7 ? colors[5] : .linkColor
            }
            put(button, width: min(396, button.fittingSize.width + 16), height: 26)
        }
        y += 12
        text(data.disclaimer, 11.5, color: 3)
        card.frame.size = NSSize(width: 460 * scale, height: (y+24)*scale)
        card.bounds = NSRect(x: 0, y: 0, width: 460, height: y+24)
        if let label = data.switcher,
           let image = NSImage(systemSymbolName: "person.crop.circle", accessibilityDescription: label) {
            let button = NSButton(image: image, target: self, action: #selector(choose(_:)))
            button.frame = NSRect(x: (14+data.inset)*scale, y: 12*scale, width: 34*scale, height: 34*scale)
            button.isBordered = false
            button.isEnabled = !data.disabled
            button.tag = 6
            button.toolTip = label
            addSubview(button)
        }
        if data.disabled { card.alphaValue = 0.55 }
        needsLayout = true
    }
}

@_cdecl("fs_login_close")
func fsLoginClose() { LinkCard.active?.removeFromSuperview() }

@_cdecl("fs_login")
func fsLogin(_ pointer: UnsafeMutableRawPointer, _ bytes: UnsafePointer<UInt8>, _ length: Int,
             _ pixels: UnsafePointer<UInt8>, _ count: Int, _ mark: UnsafePointer<UInt8>, _ markLength: Int,
             _ notify: @escaping @convention(c) (Int32) -> Void) {
    fsLoginClose()
    let host = Unmanaged<NSView>.fromOpaque(pointer).takeUnretainedValue()
    guard let data = try? JSONDecoder().decode(LinkSnapshot.self, from: Data(bytes: bytes, count: length)) else { return }
    let view = LinkCard(frame: host.bounds)
    view.autoresizingMask = [.width, .height]
    host.addSubview(view, positioned: .above, relativeTo: nil)
    view.setup(data, pixels: Data(bytes: pixels, count: count), logo: Data(bytes: mark, count: markLength),
               scale: data.scale / (host.window?.backingScaleFactor ?? 2), action: notify)
    LinkCard.active = view
}

#if FS_WHATS_DEMO
@_cdecl("fs_login_overlay")
func fsLoginOverlay(_ bytes: UnsafeMutablePointer<UInt8>, _ width: UInt32, _ height: UInt32) {
    guard let card = LinkCard.active else { return }
    overlayNativeView(card, in: card, on: bytes, width: width, height: height)
}
#endif
