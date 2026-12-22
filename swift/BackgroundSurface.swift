import AppKit
import QuartzCore

// This surface belongs to the root, not a particular chat. It never participates
// in hit testing. The split panes and their glass controls remain above it.
private var backgroundAssociation: UInt8 = 0
private typealias ReleaseImage = @convention(c) (UnsafeRawPointer) -> Void

private final class BackgroundPixels {
    let owner: UnsafeRawPointer
    let release: ReleaseImage
    init(_ owner: UnsafeRawPointer, _ release: @escaping ReleaseImage) {
        self.owner = owner
        self.release = release
    }
    deinit { release(owner) }
}

private struct ChatBackgroundStyle: Equatable {
    let scale: CGFloat
    let rail: CGFloat
    let side: CGFloat
    let top: CGFloat
    let line: CGFloat
    let sidebar: UInt32
    let navigation: UInt32
    let divider: UInt32
    let chat: UInt32
    let mode: UInt8
    let generation: UInt64
    let density: CGFloat
}

private func backgroundColor(_ rgba: UInt32) -> CGColor {
    func channel(_ shift: Int) -> CGFloat { CGFloat((rgba >> shift) & 255) / 255 }
    return NSColor(srgbRed: channel(24), green: channel(16), blue: channel(8),
                   alpha: channel(0)).cgColor
}

private final class BackgroundSurface: NSView {
    // Opaque or translucent fills occupy disjoint rectangles so the rail
    // doesn't composite a second sidebar tint over the window material.
    private let navigation = CALayer()
    private let lights = CALayer()
    private let sidebar = CALayer()
    private let divider = CALayer()
    private let detail = CALayer()
    private let rows = CAReplicatorLayer()
    private let columns = CAReplicatorLayer()
    private let bitmap = CALayer()
    private var style: ChatBackgroundStyle?
    private var pixels = CGSize.zero
    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override init(frame: NSRect) {
        super.init(frame: frame)
        autoresizingMask = [.width, .height]
        setAccessibilityElement(false)
        wantsLayer = true
        for part in [navigation, lights, sidebar, detail, divider] { layer?.addSublayer(part) }
        detail.masksToBounds = true
        detail.addSublayer(rows)
        rows.addSublayer(columns)
        columns.addSublayer(bitmap)
    }
    required init?(coder: NSCoder) { nil }

    func update(_ input: ChatBackgroundStyle, bounds hostBounds: NSRect) -> Bool {
        if frame != hostBounds { frame = hostBounds }
        if input != style {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            if style?.mode != input.mode || style?.generation != input.generation {
                bitmap.contents = nil
                pixels = .zero
            }
            style = input
            navigation.backgroundColor = backgroundColor(input.navigation)
            lights.backgroundColor = backgroundColor(input.sidebar)
            sidebar.backgroundColor = lights.backgroundColor
            divider.backgroundColor = backgroundColor(input.divider)
            detail.backgroundColor = backgroundColor(input.chat)
            position()
            CATransaction.commit()
        }
        return input.mode != 0 && bitmap.contents == nil
    }

    func displayImage(_ image: CGImage) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        pixels = CGSize(width: image.width, height: image.height)
        bitmap.contents = image
        position()
        CATransaction.commit()
    }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        position()
        CATransaction.commit()
    }

    private func position() {
        guard let s = style else { return }
        let height = bounds.height
        let edge = min(s.side, bounds.width)
        let rail = min(s.rail, edge)
        let top = min(s.top, height)
        navigation.frame = CGRect(x: 0, y: top, width: rail, height: height - top)
        lights.frame = CGRect(x: 0, y: 0, width: rail, height: top)
        sidebar.frame = CGRect(x: rail, y: 0, width: edge - rail, height: height)
        divider.frame = CGRect(x: edge - s.line, y: 0, width: edge == 0 ? 0 : s.line, height: height)
        detail.frame = CGRect(x: edge, y: 0, width: bounds.width - edge, height: height)
        guard pixels.width > 0, pixels.height > 0 else { return }
        rows.frame = detail.bounds
        columns.frame = rows.bounds
        if s.mode == 1 {
            // The bitmap origin stays fixed in window coordinates while the
            // sidebar changes size. Core Animation reuses one 940px texture.
            let w = pixels.width * s.scale / s.density
            let h = pixels.height * s.scale / s.density
            let offset = edge.truncatingRemainder(dividingBy: w)
            bitmap.contentsGravity = .resize
            bitmap.frame = CGRect(x: -offset, y: 0, width: w, height: h)
            columns.instanceTransform = CATransform3DMakeTranslation(w, 0, 0)
            rows.instanceTransform = CATransform3DMakeTranslation(0, h, 0)
            columns.instanceCount = max(1, Int(ceil((detail.bounds.width + offset) / w)))
            rows.instanceCount = max(1, Int(ceil(height / h)))
        } else {
            columns.instanceCount = 1
            rows.instanceCount = 1
            bitmap.contentsGravity = .resizeAspectFill
            bitmap.frame = detail.bounds
        }
    }
}

@_cdecl("fs_background")
public func syncWindowBackground(_ view: UnsafeMutableRawPointer, _ ppp: Double,
                                _ rail: Double, _ sidebar: Double, _ header: Double,
                                _ colors: UnsafePointer<UInt32>, _ mode: UInt8,
                                _ generation: UInt64, _ density: Double) -> Bool {
    let host = Unmanaged<NSView>.fromOpaque(view).takeUnretainedValue()
    guard let window = host.window, ppp.isFinite, ppp > 0 else { return false }
    let background: BackgroundSurface
    if let existing = objc_getAssociatedObject(host, &backgroundAssociation) as? BackgroundSurface {
        background = existing
    } else {
        background = BackgroundSurface(frame: host.bounds)
        objc_setAssociatedObject(host, &backgroundAssociation, background, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    if host.subviews.first !== background {
        host.addSubview(background, positioned: .below, relativeTo: nil)
    }
    let scale = ppp / window.backingScaleFactor
    let top = window.styleMask.contains(.fullScreen) ? 0 : header * scale
    let style = ChatBackgroundStyle(scale: scale, rail: rail * scale, side: sidebar * scale,
                                top: top, line: 1 / window.backingScaleFactor,
                                sidebar: colors[0], navigation: colors[1], divider: colors[2],
                                chat: colors[3], mode: mode, generation: generation, density: density)
    return background.update(style, bounds: host.bounds)
}

@_cdecl("fs_background_pixels")
public func syncBackgroundImage(_ view: UnsafeMutableRawPointer, _ bytes: UnsafeRawPointer,
                               _ width: Int, _ height: Int, _ owner: UnsafeRawPointer,
                               _ release: @escaping @convention(c) (UnsafeRawPointer) -> Void) {
    let host = Unmanaged<NSView>.fromOpaque(view).takeUnretainedValue()
    let reference = Unmanaged.passRetained(BackgroundPixels(owner, release))
    guard let provider = CGDataProvider(dataInfo: reference.toOpaque(), data: bytes,
            size: width * height * 4, releaseData: { info, _, _ in
                if let info { Unmanaged<BackgroundPixels>.fromOpaque(info).release() }
            }) else { reference.release(); return }
    guard let background = objc_getAssociatedObject(host, &backgroundAssociation) as? BackgroundSurface,
          let space = CGColorSpace(name: CGColorSpace.sRGB),
          let image = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                            bytesPerRow: width * 4, space: space,
                            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                            provider: provider, decode: nil, shouldInterpolate: true,
                            intent: .defaultIntent) else { return }
    background.displayImage(image)
}
