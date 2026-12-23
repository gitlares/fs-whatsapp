import AppKit
import AVFoundation
import CoreImage
import ImageIO

// One borrowed decoder frame at a time. CIImage retains the IOSurface on
// return. A software frame has to be copied because Rust owns its bytes.
final class HistoryMovie {
    private(set) var key: UInt64 = 0
    private(set) var image: NSImage?
    private(set) var progress: CGFloat = 0
    private(set) var speed: Float = 1
    private(set) var playing = false
    private(set) var muted = false
    private var serial: UInt64 = 0

    func update(_ movie: FSHMovie) -> Bool {
        let changed = key != movie.key || serial != movie.serial
        guard changed || progress != CGFloat(movie.progress) || speed != movie.speed ||
              muted != (movie.muted != 0) || playing != (movie.playing != 0) else { return false }
        key = movie.key
        serial = movie.serial
        progress = CGFloat(movie.progress)
        speed = movie.speed
        playing = movie.playing != 0
        muted = movie.muted != 0
        if changed { image = Self.frame(movie) }
        return true
    }

    static func frame(_ movie: FSHMovie) -> NSImage? {
        if let ptr = movie.surface {
            let buffer = Unmanaged<CVPixelBuffer>.fromOpaque(ptr).takeUnretainedValue()
            let rep = NSCIImageRep(ciImage: CIImage(cvPixelBuffer: buffer))
            let frame = NSImage(size: rep.size)
            frame.addRepresentation(rep)
            return frame
        }
        let w = Int(movie.width), h = Int(movie.height)
        guard let rgba = movie.rgba, w > 0, h > 0, w <= 1920, h <= 1920,
              let provider = CGDataProvider(data: Data(bytes: rgba, count: w*h*4) as CFData),
              let cg = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32,
                  bytesPerRow: w*4, space: CGColorSpaceCreateDeviceRGB(),
                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                  provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        return NSImage(cgImage: cg, size: .zero)
    }
}

// Only the card under the pointer can animate. Never decode a whole sequence
// into an NSImage array, or let playback intercept the click on the card.
final class HistoryMotion {
    private let live: Bool
    private weak var card: HistoryMedia?
    private weak var view: HistoryText?
    private var player: AVQueuePlayer?
    private var looper: AVPlayerLooper?
    private var layer: AVPlayerLayer?
    private var pending: DispatchWorkItem?
    private static let queue = DispatchQueue(label: "FSWhats.history.hover", qos: .userInitiated)
    private(set) var image: NSImage?

    init(card: HistoryMedia, view: HistoryText, path: String, live: Bool = false) {
        self.live = live
        self.card = card
        self.view = view
        let url = URL(fileURLWithPath: path)
        Self.queue.async { [weak self] in
            guard self != nil else { return }
            guard let file = try? FileHandle(forReadingFrom: url) else { return }
            defer { try? file.close() }
            // ImageIO may also recognize an MP4 as a single still image.
            if let header = try? file.read(upToCount: 8),
               header.count == 8, header.suffix(4) == Data("ftyp".utf8) {
                DispatchQueue.main.async { [weak self] in self?.loop(url) }
                return
            }
            guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return }
            let count = CGImageSourceGetCount(source)
            guard count > 1, count <= 1000 else { return }
            self?.decode(source, index: 0, count: count)
        }
    }

    private func loop(_ url: URL) {
        guard let card, let view, view.visibleCards.contains(card) else { return }
        let asset = AVURLAsset(url: url, options: [
            AVURLAssetReferenceRestrictionsKey: AVAssetReferenceRestrictions.forbidAll.rawValue
        ])
        let player = AVQueuePlayer()
        player.isMuted = true
        self.player = player
        looper = AVPlayerLooper(player: player, templateItem: AVPlayerItem(asset: asset))
        let layer = AVPlayerLayer(player: player)
        layer.videoGravity = .resizeAspectFill
        layer.cornerRadius = 8
        layer.masksToBounds = true
        self.layer = layer
        place(card.rect)
        view.wantsLayer = true
        view.layer?.addSublayer(layer)
        player.play()
    }

    func place(_ rect: NSRect) {
        guard let layer, layer.frame != rect else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.frame = rect
        if live {
            // Keep the painted pause button above the video, including in albums.
            let mask = CAShapeLayer()
            let path = CGMutablePath()
            path.addRect(layer.bounds)
            path.addEllipse(in: CGRect(x: 4, y: 4, width: 28, height: 28))
            mask.fillRule = .evenOdd
            mask.path = path
            layer.mask = mask
        }
        CATransaction.commit()
    }

    private func decode(_ source: CGImageSource, index: Int, count: Int) {
        let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: 640, kCGImageSourceShouldCacheImmediately: true]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(source, index, options as CFDictionary) else { return }
        let info = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any]
        let gif = info?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
        let webp = info?[kCGImagePropertyWebPDictionary] as? [CFString: Any]
        let delay = (gif?[kCGImagePropertyGIFDelayTime] ?? webp?[kCGImagePropertyWebPDelayTime]) as? Double ?? 0.1
        DispatchQueue.main.async { [weak self] in
            guard let self, let card = self.card, let view = self.view, view.visibleCards.contains(card) else { return }
            self.image = NSImage(cgImage: cg, size: .zero)
            view.setNeedsDisplay(card.rect)
            let next = DispatchWorkItem { [weak self] in
                self?.decode(source, index: (index + 1) % count, count: count)
            }
            self.pending = next
            Self.queue.asyncAfter(deadline: .now() + min(5, max(1.0/30, delay)), execute: next)
        }
    }

    deinit {
        pending?.cancel()
        player?.pause()
        looper?.disableLooping()
        layer?.removeFromSuperlayer()
    }
}

/// The hourglass of a download. Core Animation turns it over, rests and turns
/// it again without drawing the message for each frame.
final class HistoryWait {
    private static let period = 3.6
    let layer = CALayer()
    private var color: NSColor?

    func place(_ center: NSPoint, color: NSColor, in parent: CALayer, scale: CGFloat) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        if self.color != color || layer.contentsScale != scale {
            guard let icon = HistoryMedia.icon("hourglass", color: color) else { return }
            self.color = color
            layer.contentsScale = scale
            layer.contents = icon.layerContents(forContentsScale: scale)
            layer.bounds.size = icon.size
        }
        layer.position = center
        if layer.superlayer !== parent { parent.addSublayer(layer) }
        guard layer.animation(forKey: "turn") == nil else { return }
        let turn = CAKeyframeAnimation(keyPath: "transform.rotation.z")
        turn.values = [0, 0, Double.pi, Double.pi, 2 * Double.pi]
        turn.keyTimes = [0, 0.25, 0.5, 0.75, 1]
        turn.timingFunctions = (0..<4).map { _ in CAMediaTimingFunction(name: .easeInEaseOut) }
        turn.duration = Self.period
        turn.repeatCount = .infinity
        turn.isRemovedOnCompletion = false
        // One clock for all: a row rebuilt halfway through does not start over.
        turn.timeOffset = CACurrentMediaTime().truncatingRemainder(dividingBy: Self.period)
        layer.add(turn, forKey: "turn")
    }

    deinit { layer.removeFromSuperlayer() }
}
