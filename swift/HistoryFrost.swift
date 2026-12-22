import AppKit
import Accelerate

// Only the two narrow strips behind the controls are rasterized. Use the
// same half-resolution Gaussian and saturation as the original transcript.
private final class HistoryBand: NSView {
    private let blur = CALayer()
    private let veil = CAGradientLayer()
    private let fade = CAGradientLayer()
    private var bitmap: NSBitmapImageRep?
    private var scratch = [UInt8]()
    private var tint: NSColor?
    private var ease: CGFloat = 0
    private(set) var stops = [(CGFloat, CGFloat)]()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        blur.mask = fade
        layer?.addSublayer(blur)
        layer?.addSublayer(veil)
        for gradient in [veil, fade] {
            gradient.startPoint = CGPoint(x: 0.5, y: 1)
            gradient.endPoint = CGPoint(x: 0.5, y: 0)
        }
    }

    required init?(coder: NSCoder) { fatalError() }

    func apply(_ band: FSHBand, scale: CGFloat, top: Bool) -> Bool {
        let rect = historyRect(band.rect, scale)
        let hidden = band.shown == 0 || rect.height < 2 || rect.width < 2
        let color = historyColor(band.veil)
        let transition = min(band.ease * scale, rect.height)
        guard frame != rect || isHidden != hidden || color != tint || ease != transition else { return false }
        if frame.size != rect.size || hidden { releaseBuffers() }
        frame = rect
        isHidden = hidden
        tint = color
        ease = transition
        guard !hidden else { return true }
        blur.frame = bounds
        veil.frame = bounds
        fade.frame = bounds
        let edge = ease / rect.height
        stops = top ? [(0, 1)] : []
        for i in 0...8 {
            let t = CGFloat(i) / 8
            let smooth = t * t * (3 - 2 * t)
            stops.append((top ? 1 - edge + edge * t : edge * t, top ? 1 - smooth : smooth))
        }
        if !top { stops.append((1, 1)) }
        veil.locations = stops.map { NSNumber(value: Double($0.0)) }
        fade.locations = veil.locations
        fade.colors = stops.map { NSColor.black.withAlphaComponent($0.1).cgColor }
        veil.colors = stops.map { color.withAlphaComponent(color.alphaComponent * $0.1).cgColor }
        return true
    }

    func releaseBuffers() {
        bitmap = nil
        scratch = []
        blur.contents = nil
    }

    func refresh(_ text: HistoryText, origin: NSPoint, preview: NSRect?) {
        guard !isHidden else { return }
        let strip = frame.offsetBy(dx: origin.x, dy: origin.y)
        if let preview, !strip.intersects(preview) { return }
        guard strip.intersects(text.bounds) else {
            blur.contents = nil
            return
        }
        // Capture at the blur resolution. The bitmap's point size still covers
        // the entire strip, including on Retina and after switching displays.
        let scale = (text.window?.backingScaleFactor ?? 2) / 2
        let w = max(2, Int(ceil(strip.width * scale)))
        let h = max(2, Int(ceil(strip.height * scale)))
        if bitmap?.pixelsWide != w || bitmap?.pixelsHigh != h {
            bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h,
                bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                colorSpaceName: .deviceRGB, bytesPerRow: w * 4, bitsPerPixel: 32)
            bitmap?.size = strip.size
            scratch = [UInt8](repeating: 0, count: w * h * 4)
        }
        guard let bitmap, let data = bitmap.bitmapData else { return }
        memset(data, 0, bitmap.bytesPerRow * h)
        text.cacheDisplay(in: strip, to: bitmap)
        var src = vImage_Buffer(data: data, height: UInt(h), width: UInt(w), rowBytes: bitmap.bytesPerRow)
        let kernel: [Int16] = [441, 1218, 441, 1218, 3364, 1218, 441, 1218, 441]
        let saturate: [Int16] = [1236, -64, -64, 0, -215, 1086, -215, 0, -22, -22, 1278, 0, 0, 0, 0, 1000]
        scratch.withUnsafeMutableBytes { bytes in
            var dst = vImage_Buffer(data: bytes.baseAddress, height: UInt(h), width: UInt(w), rowBytes: w * 4)
            vImageConvolve_ARGB8888(&src, &dst, nil, 0, 0, kernel, 3, 3, 10000, nil, vImage_Flags(kvImageEdgeExtend))
            vImageMatrixMultiply_ARGB8888(&dst, &src, saturate, 1000, nil, nil, vImage_Flags(kvImageNoFlags))
        }
        blur.contents = bitmap.cgImage
    }
}

final class HistoryFrost {
    private let top = HistoryBand()
    private let bottom = HistoryBand()
    private let mask = CAGradientLayer()
    private var viewport = NSRect.zero

    func attach(to view: NSView) {
        view.addSubview(top)
        view.addSubview(bottom)
        mask.startPoint = CGPoint(x: 0.5, y: 1)
        mask.endPoint = CGPoint(x: 0.5, y: 0)
    }

    func apply(_ f: FSHFrame, scale: CGFloat, area: NSRect, scroll: NSScrollView) -> Bool {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        let first = top.apply(f.band, scale: scale, top: true)
        let second = bottom.apply(f.bottom_band, scale: scale, top: false)
        guard first || second || area != viewport else { return false }
        viewport = area
        var colors = [CGColor]()
        var locations = [NSNumber]()
        func stop(_ y: CGFloat, _ strength: CGFloat) {
            let t = min(1, max(y / max(1, area.height), locations.last?.doubleValue ?? 0))
            locations.append(NSNumber(value: Double(t)))
            colors.append(NSColor.black.withAlphaComponent(1 - strength).cgColor)
        }
        stop(0, 0)
        for band in [top, bottom] where !band.isHidden {
            let y = band.frame.minY - area.minY
            if band === bottom { stop(y, 0) }
            for (t, strength) in band.stops { stop(y + t * band.frame.height, strength) }
            if band === top { stop(y + band.frame.height, 0) }
        }
        stop(area.height, 0)
        mask.frame = scroll.bounds
        mask.colors = colors
        mask.locations = locations
        scroll.layer?.mask = mask
        return true
    }

    func releaseBuffers() {
        top.releaseBuffers()
        bottom.releaseBuffers()
    }

    func refresh(_ text: HistoryText, scroll: NSScrollView, preview: NSRect?) {
        let origin = NSPoint(x: scroll.contentView.bounds.minX - viewport.minX,
                             y: scroll.contentView.bounds.minY - viewport.minY)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        top.refresh(text, origin: origin, preview: preview)
        bottom.refresh(text, origin: origin, preview: preview)
        CATransaction.commit()
    }
}
