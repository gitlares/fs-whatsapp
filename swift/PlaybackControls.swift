import AppKit

private func playbackInk(_ bytes: UnsafePointer<UInt8>, _ index: Int) -> NSColor {
    let p = bytes.advanced(by: index * 4)
    return NSColor(srgbRed: CGFloat(p[0]) / 255, green: CGFloat(p[1]) / 255,
                   blue: CGFloat(p[2]) / 255, alpha: CGFloat(p[3]) / 255)
}

private class PlaybackControls: NSView {
    var wake: (@convention(c) () -> Void)?
    var scale: CGFloat = 1
    var pending: Int32 = 0
    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    func button(_ tag: Int, _ symbol: String?) -> NSButton {
        let b = NSButton(title: "", target: self, action: #selector(pressed(_:)))
        b.tag = tag
        b.isBordered = false
        if let symbol {
            b.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            b.imagePosition = .imageOnly
        }
        addSubview(b)
        return b
    }

    @objc func pressed(_ sender: NSButton) {
        guard sender.isEnabled, pending == 0 else { return }
        pending = Int32(sender.tag)
        wake?()
    }

    func take() -> Int32 {
        defer { pending = 0 }
        return pending
    }
}

private final class CameraPreview: PlaybackControls {
    let picture = CALayer()
    let note = NSTextField(labelWithString: "")
    lazy var close = button(1, "xmark")
    lazy var shutter = button(2, "camera.fill")

    override init(frame: NSRect) {
        super.init(frame: frame)
        autoresizingMask = [.width, .height]
        wantsLayer = true
        picture.contentsGravity = .resizeAspect
        picture.setAffineTransform(CGAffineTransform(scaleX: -1, y: 1))
        layer?.addSublayer(picture)
        addSubview(note)
        close.keyEquivalent = "\u{1b}"
        close.keyEquivalentModifierMask = []
        shutter.keyEquivalent = "\r"
        shutter.keyEquivalentModifierMask = []
        shutter.wantsLayer = true
        shutter.nextKeyView = close
        close.nextKeyView = shutter
    }
    required init?(coder: NSCoder) { nil }

    override func layout() {
        super.layout()
        let margin = 28 * scale
        let side = 56 * scale
        let inset = margin + side + 12 * scale
        let mid = bounds.midX
        // Keep the reflection on a dedicated layer. AppKit resets the transform
        // of a view's backing layer as it lays out the window.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.bounds = NSRect(x: 0, y: 0, width: max(0, bounds.width - 2 * margin),
                                height: max(0, bounds.height - 2 * inset))
        picture.position = NSPoint(x: mid, y: bounds.midY)
        CATransaction.commit()
        note.sizeToFit()
        note.frame.origin = NSPoint(x: mid - note.frame.width / 2, y: bounds.midY - note.frame.height / 2)
        close.frame = NSRect(x: bounds.width - margin - side, y: margin, width: side, height: side)
        shutter.frame = NSRect(x: mid - side / 2, y: bounds.height - margin - side, width: side, height: side)
        shutter.layer?.cornerRadius = side / 2
    }
}

private final class PreviewPixels {
    let owner: UnsafeMutableRawPointer
    let release: @convention(c) (UnsafeMutableRawPointer) -> Void
    init(_ owner: UnsafeMutableRawPointer, _ release: @convention(c) (UnsafeMutableRawPointer) -> Void) {
        self.owner = owner
        self.release = release
    }
    deinit { release(owner) }
}

// The Rust box is kept until Core Graphics releases the frame. No second
// pixel buffer, no long-lived texture and no display link.
@_cdecl("fs_viewfinder")
func fsViewfinder(_ raw: UnsafeMutableRawPointer, _ visible: Bool, _ failed: Bool,
                  _ ppp: Double, _ owner: UnsafeMutableRawPointer?, _ pixels: UnsafeRawPointer?,
                  _ width: Int, _ height: Int, _ release: @escaping @convention(c) (UnsafeMutableRawPointer) -> Void,
                  _ labels: UnsafePointer<UnsafePointer<CChar>>, _ colors: UnsafePointer<UInt8>,
                  _ wake: @convention(c) () -> Void) -> Int32 {
    let root = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let old = root.subviews.first { $0 is CameraPreview } as? CameraPreview
    guard visible, let window = root.window else {
        if let owner { release(owner) }
        old?.removeFromSuperview()
        return 0
    }
    let preview = old ?? CameraPreview(frame: root.bounds)
    if old == nil {
        root.addSubview(preview, positioned: .above, relativeTo: nil)
    }
    preview.wake = wake
    preview.scale = ppp / window.backingScaleFactor
    preview.layer?.backgroundColor = playbackInk(colors, 0).cgColor
    preview.shutter.layer?.backgroundColor = playbackInk(colors, 1).cgColor
    preview.shutter.contentTintColor = playbackInk(colors, 2)
    preview.close.contentTintColor = playbackInk(colors, 3)
    preview.close.toolTip = String(cString: labels[0])
    preview.shutter.toolTip = String(cString: labels[1])
    preview.close.setAccessibilityLabel(preview.close.toolTip)
    preview.shutter.setAccessibilityLabel(preview.shutter.toolTip)
    preview.note.stringValue = String(cString: labels[2])
    preview.note.textColor = playbackInk(colors, 3)
    preview.note.font = .systemFont(ofSize: 15 * preview.scale)
    if let owner {
        let storage = Unmanaged.passRetained(PreviewPixels(owner, release))
        if let pixels, let provider = CGDataProvider(dataInfo: storage.toOpaque(),
                data: pixels, size: width * height * 4, releaseData: { info, _, _ in
                    if let info { Unmanaged<PreviewPixels>.fromOpaque(info).release() }
                }) {
            let image = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            preview.picture.contents = image
            CATransaction.commit()
        } else {
            storage.release()
        }
    }
    preview.shutter.isEnabled = !failed && preview.picture.contents != nil
    preview.picture.isHidden = !preview.shutter.isEnabled
    preview.note.isHidden = preview.shutter.isEnabled
    preview.needsLayout = true
    if old == nil { window.makeFirstResponder(preview.shutter.isEnabled ? preview.shutter : preview.close) }
    return preview.take()
}

private final class VoiceControls: PlaybackControls {
    var target: UInt64?
    lazy var toggle = button(1, "play.fill")
    lazy var stop = button(2, "xmark")
    lazy var open = button(3, nil)
    let clock = NSTextField(labelWithString: "")
    let progress = NSView()
    var base = NSColor.windowBackgroundColor
    var hover = NSColor.controlBackgroundColor
    var fraction: CGFloat = 0
    private var tracking: NSTrackingArea?

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        addSubview(clock)
        progress.wantsLayer = true
        addSubview(progress)
        toggle.wantsLayer = true
        open.alignment = .left
        open.lineBreakMode = .byTruncatingTail
    }
    required init?(coder: NSCoder) { nil }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .inVisibleRect,
            .activeInKeyWindow], owner: self, userInfo: nil)
        tracking = area
        addTrackingArea(area)
    }

    override func mouseEntered(with event: NSEvent) { layer?.backgroundColor = hover.cgColor }
    override func mouseExited(with event: NSEvent) { layer?.backgroundColor = base.cgColor }
    override func mouseDown(with event: NSEvent) { pressed(open) }

    override func layout() {
        super.layout()
        let side = 28 * scale
        let inset = 12 * scale
        toggle.frame = NSRect(x: inset, y: bounds.midY - side / 2, width: side, height: side)
        toggle.layer?.cornerRadius = side / 2
        stop.frame = NSRect(x: bounds.width - inset - side, y: toggle.frame.minY, width: side, height: side)
        clock.sizeToFit()
        clock.frame.origin = NSPoint(x: stop.frame.minX - 8 * scale - clock.frame.width,
                                     y: bounds.midY - clock.frame.height / 2)
        let start = toggle.frame.maxX + 10 * scale
        open.frame = NSRect(x: start, y: 0, width: max(0, clock.frame.minX - 8 * scale - start),
                            height: bounds.height)
        progress.frame = NSRect(x: 0, y: bounds.height - 2 * scale, width: bounds.width * fraction,
                                height: 2 * scale)
    }
}

@_cdecl("fs_voice_bar")
func fsVoiceBar(_ raw: UnsafeMutableRawPointer, _ layout: UnsafePointer<Double>?,
                _ labels: UnsafePointer<UnsafePointer<CChar>>?, _ colors: UnsafePointer<UInt8>?,
                _ playing: Bool, _ target: UInt64, _ wake: @convention(c) () -> Void) -> Int32 {
    let root = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let old = root.subviews.first { $0 is VoiceControls } as? VoiceControls
    guard let layout, let labels, let colors, let window = root.window else {
        old?.removeFromSuperview()
        return 0
    }
    let s = layout[4] / window.backingScaleFactor
    var frame = NSRect(x: layout[0] * s, y: layout[1] * s, width: layout[2] * s, height: layout[3] * s)
    if !root.isFlipped { frame.origin.y = root.bounds.height - frame.maxY }
    let bar = old ?? VoiceControls(frame: frame)
    if old == nil { root.addSubview(bar) }
    if bar.target != target {
        bar.pending = 0
        bar.target = target
    }
    bar.wake = wake
    bar.scale = s
    bar.frame = frame
    bar.fraction = layout[5]
    bar.base = playbackInk(colors, 0)
    bar.hover = playbackInk(colors, 1)
    bar.layer?.backgroundColor = (bar.bounds.contains(bar.convert(window.mouseLocationOutsideOfEventStream,
        from: nil)) ? bar.hover : bar.base).cgColor
    bar.open.attributedTitle = NSAttributedString(string: String(cString: labels[0]), attributes: [
        .foregroundColor: playbackInk(colors, 2), .font: NSFont.systemFont(ofSize: 13 * s)])
    bar.clock.stringValue = String(cString: labels[1])
    bar.clock.font = .monospacedDigitSystemFont(ofSize: 12 * s, weight: .regular)
    bar.clock.textColor = playbackInk(colors, 3)
    let accent = playbackInk(colors, 4)
    bar.toggle.contentTintColor = accent
    bar.toggle.image = NSImage(systemSymbolName: playing ? "pause.fill" : "play.fill", accessibilityDescription: nil)
    bar.toggle.layer?.backgroundColor = accent.withAlphaComponent(0.12).cgColor
    bar.progress.layer?.backgroundColor = accent.cgColor
    bar.stop.contentTintColor = playbackInk(colors, 3)
    bar.toggle.toolTip = String(cString: labels[2])
    bar.stop.toolTip = String(cString: labels[3])
    bar.toggle.setAccessibilityLabel(bar.toggle.toolTip)
    bar.stop.setAccessibilityLabel(bar.stop.toolTip)
    bar.open.setAccessibilityLabel(String(cString: labels[4]))
    bar.needsLayout = true
    return bar.take()
}
