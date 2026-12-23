import AppKit
import ImageIO

// These values match history/native/media.rs. A card never owns a URL to open
// or a download token. Only Rust can resolve a click against the live chat.
final class HistoryMedia: NSTextAttachmentCell {
    enum Kind: UInt8 { case photo = 1, video, file, audio, link, sticker, gif, note, map }
    let key: UInt64
    let kind: Kind
    let downloadState: UInt8
    private let auxiliary: UInt8
    private let clip: String
    private var soundPlaying = false
    private var hovered = false
    private let heading: String
    private let detail: String
    private let domain: String
    private let path: String
    private let ratio: CGFloat
    private let bytes: Data
    private let ink, dim, accent: NSColor
    private let fonts: HistoryFonts
    private(set) var rect = NSRect.zero
    private var extent = NSSize.zero
    private var previewImage: NSImage?
    private var motion: HistoryMotion?
    private weak var movie: HistoryMovie?
    // A download can wait beside a clip's own, so each place has its glass.
    private(set) var waits: [HistoryWait] = []
    private var waiting = 0
    private weak var host: NSView?
    var moving: Bool { motion != nil }

    func hover(_ inside: Bool, in view: HistoryText) {
        if hovered != inside {
            hovered = inside
            if kind == .note { view.setNeedsDisplay(rect) }
        }
        guard !soundPlaying, kind == .sticker || kind == .gif, downloadState == 0, !path.isEmpty else { return }
        if inside && motion == nil && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            motion = HistoryMotion(card: self, view: view, path: path)
        } else if !inside && motion != nil {
            motion = nil
            view.setNeedsDisplay(rect)
        }
    }

    private var attempted = false
    private var requested = false
    private var work: Operation?
    private static let decoders: OperationQueue = {
        let queue = OperationQueue()
        queue.qualityOfService = .userInitiated
        queue.maxConcurrentOperationCount = 2
        return queue
    }()

    init(_ card: FSHMedia, key: UInt64, ink: NSColor, dim: NSColor, accent: NSColor, fonts: HistoryFonts = .system) {
        self.fonts = fonts
        self.key = key
        kind = Kind(rawValue: card.kind) ?? .file
        downloadState = card.state
        auxiliary = card.auxiliary
        clip = card.clip.string
        heading = card.title.string
        detail = card.detail.string
        domain = card.domain.string
        path = card.path.string
        self.ink = ink
        self.dim = dim
        self.accent = accent
        ratio = card.width > 0 && card.height > 0 ? CGFloat(card.width) / CGFloat(card.height) : 1.5
        if let data = card.data, card.len > 0, card.len <= 65536 {
            bytes = Data(bytes: data, count: card.len)
        } else { bytes = Data() }
        super.init(textCell: "")
    }
    required init(coder: NSCoder) { fatalError() }
    deinit { work?.cancel() }

    func fit(_ width: CGFloat) {
        let limit = max(1, floor(width * 0.65) - 27)
        switch kind {
        case .sticker, .note:
            let side = min(kind == .note ? 220 : 180, limit)
            extent = NSSize(width: side, height: side)
        case .photo, .video, .gif:
            let w = min(320, limit, max(96, floor(440 * ratio)))
            extent = NSSize(width: w, height: min(440, max(80, round(w / ratio))))
        case .map:
            let w = min(300, limit)
            extent = NSSize(width: w, height: round(w * 0.56))
        case .audio: extent = NSSize(width: min(320, limit), height: 46)
        case .file: extent = NSSize(width: min(264, limit), height: 56)
        case .link: extent = NSSize(width: min(320, limit), height: 76)
        }
    }

    override func cellSize() -> NSSize { extent }

    // A row rebuild can change a receipt or a caption without changing
    // the picture. Only reuse the same source in the same account and chat.
    func adoptPreview(from old: HistoryMedia) -> Bool {
        guard old.key == key, old.kind == kind, let image = old.previewImage,
              bytes == old.bytes, !bytes.isEmpty || !path.isEmpty,
              path == old.path || (old.path.isEmpty && !bytes.isEmpty) else { return false }
        previewImage = image
        attempted = path == old.path
        rect = old.rect
        return true
    }

    func releasePreview() {
        motion = nil
        movie = nil
        waits = []
        soundPlaying = false
        hovered = false
        work?.cancel()
        work = nil
        previewImage = nil
        attempted = false
        rect = .zero
    }

    private func requestPreview(in view: NSView) {
        guard !attempted, kind != .audio, !bytes.isEmpty || !path.isEmpty else { return }
        attempted = true
        let path = kind == .gif && !bytes.isEmpty ? "" : self.path
        let pixels = max(64, min(880, ceil(max(rect.width, rect.height) * (view.window?.backingScaleFactor ?? 2))))
        let job = BlockOperation()
        job.addExecutionBlock { [weak self, weak view, weak job, path, bytes] in
            guard job?.isCancelled == false else { return }
            let source = path.isEmpty
                ? CGImageSourceCreateWithData(bytes as CFData, nil)
                : CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil)
            let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: pixels,
                kCGImageSourceShouldCacheImmediately: true]
            guard let source, let thumb = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary),
                  job?.isCancelled == false else { return }
            DispatchQueue.main.async { [weak self, weak view, weak job] in
                guard let self, let view, let job, self.work === job, !job.isCancelled,
                      view.visibleRect.intersects(self.rect) else { return }
                self.previewImage = NSImage(cgImage: thumb, size: .zero)
                view.setNeedsDisplay(self.rect)
                (view as? HistoryText)?.previewReady?(self.rect)
            }
        }
        work = job
        Self.decoders.addOperation(job)
    }

    /// A viewer opened by this click grows from here.
    func markOrigin(in view: NSView) {
        PreviewOrigin.mark(view, rect, previewImage?.cgImage(forProposedRect: nil, context: nil, hints: nil))
    }

    func action(at point: NSPoint) -> Int32? {
        guard kind != .map, rect.contains(point) else { return nil }
        if auxiliary != 0 && point.x < rect.minX + 36 && point.y < rect.minY + 36 { return 27 }
        if kind == .video, downloadState == 0 {
            if point.y < rect.minY+36 && point.x >= rect.maxX-36 { return 24 }
            if movie?.key == key && point.y > rect.maxY-32 && rect.width > 115 {
                if point.x > rect.maxX-32 { return 25 }
                if point.x < rect.minX+44 { return 26 }
                return 3000 + Int32(1000 * (point.x-rect.minX-44) / (rect.width-76))
            }
        }
        guard kind == .audio, downloadState == 0 else { return 17 }
        let x = point.x - rect.minX
        if x >= rect.width - 43 { return 19 }
        if x >= 43, rect.width > 90 {
            return 1000 + Int32(min(1000, (x - 43) * 1000 / (rect.width - 86)))
        }
        return 17
    }

    private func label(_ string: String, in box: NSRect, color: NSColor, size: CGFloat, bold: Bool = false) {
        guard box.width > 0 else { return }
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingTail
        (string as NSString).draw(in: box, withAttributes: [.paragraphStyle: style, .foregroundColor: color,
            .font: fonts.font(ofSize: size, weight: bold ? .semibold : .regular)])
    }

    /// Something is arriving: an hourglass that turns over now and then.
    private func hourglass(at center: NSPoint, color: NSColor) {
        guard let layer = host?.layer, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
            return symbol("hourglass", at: center, color: color)
        }
        if waiting == waits.count { waits.append(HistoryWait()) }
        waits[waiting].place(center, color: color, in: layer, scale: host?.window?.backingScaleFactor ?? 2)
        waiting += 1
    }

    static func icon(_ name: String, color: NSColor) -> NSImage? {
        if name == "hourglass" {
            // A palette fills the glass. The plain symbol keeps it hollow.
            guard let glass = NSImage(systemSymbolName: name, accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: 17, weight: .medium)) else { return nil }
            return NSImage(size: glass.size, flipped: false) { box in
                glass.draw(in: box)
                color.setFill()
                box.fill(using: .sourceIn)
                return true
            }
        }
        let config = NSImage.SymbolConfiguration(pointSize: 17, weight: .medium)
            .applying(.init(paletteColors: [color]))
        return NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(config)
    }

    private func symbol(_ name: String, at center: NSPoint, color: NSColor) {
        guard let icon = Self.icon(name, color: color) else { return }
        icon.draw(in: NSRect(x: center.x - icon.size.width/2, y: center.y - icon.size.height/2,
                             width: icon.size.width, height: icon.size.height),
                  from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
    }

    private func photo(_ box: NSRect) {
        let active = movie?.key == key ? movie?.image : nil
        guard let previewImage = active ?? motion?.image ?? previewImage else { return }
        let scale = max(box.width/previewImage.size.width, box.height/previewImage.size.height)
        let w = previewImage.size.width * scale, h = previewImage.size.height * scale
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(roundedRect: box, xRadius: 7, yRadius: 7).addClip()
        previewImage.draw(in: NSRect(x: box.midX-w/2, y: box.midY-h/2, width: w, height: h),
                   from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        NSGraphicsContext.restoreGraphicsState()
    }

    private func audio(_ view: HistoryText) {
        let active = view.audioKey == key
        let mid = NSPoint(x: rect.minX + 18, y: rect.midY)
        accent.withAlphaComponent(0.20).setFill()
        NSBezierPath(ovalIn: NSRect(x: rect.minX, y: rect.midY-18, width: 36, height: 36)).fill()
        symbol(active && view.playing ? "pause" : "play", at: mid, color: accent)
        let n = max(0, Int((rect.width - 86)/4))
        for i in 0..<n {
            let level = bytes.isEmpty ? 18 : CGFloat(bytes[i * bytes.count / n])
            let h = min(24, max(3, level * 0.25))
            (active && Float(i) < view.progress * Float(n) ? accent : dim.withAlphaComponent(0.5)).setFill()
            NSBezierPath(roundedRect: NSRect(x: rect.minX+43+CGFloat(4*i), y: rect.midY-6-h/2,
                width: 2.5, height: h), xRadius: 1, yRadius: 1).fill()
        }
        label(detail, in: NSRect(x: rect.minX+43, y: rect.maxY-15, width: 70, height: 15), color: dim, size: 11)
        dim.withAlphaComponent(0.12).setFill()
        let chip = NSRect(x: rect.maxX-43, y: rect.midY-10, width: 43, height: 20)
        NSBezierPath(roundedRect: chip, xRadius: 10, yRadius: 10).fill()
        let speed = String(format: "%g×", view.speed)
        label(speed, in: chip.insetBy(dx: speed.count > 2 ? 7 : 13, dy: 3), color: dim, size: 11, bold: true)
    }

    private func badge(_ view: HistoryText) {
        let sound = kind == .sticker
        let active = sound ? view.audioKey == key && view.playing : view.motionKey == key
        if sound && soundPlaying != active {
            soundPlaying = active
            motion = nil
            if (active || hovered) && downloadState == 0 && !path.isEmpty &&
                !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                motion = HistoryMotion(card: self, view: view, path: path)
            }
        } else if !sound {
            if active && !clip.isEmpty {
                if motion == nil { motion = HistoryMotion(card: self, view: view, path: clip, live: true) }
                motion?.place(rect)
            } else { motion = nil }
        }
        let icon = auxiliary == 3 ? "exclamationmark.circle" :
            sound ? (active ? "speaker.wave.2" : "speaker.slash") : (active ? "pause.fill" : "play.fill")
        NSColor.black.withAlphaComponent(0.55).setFill()
        NSBezierPath(ovalIn: NSRect(x: rect.minX+4, y: rect.minY+4, width: 28, height: 28)).fill()
        let mid = NSPoint(x: rect.minX+18, y: rect.minY+18)
        if auxiliary == 2 { hourglass(at: mid, color: .white) } else { symbol(icon, at: mid, color: .white) }
    }

    private func note(_ view: HistoryText) {
        let active = view.movie.key == key
        let playing = active && view.movie.playing
        let mid = NSPoint(x: rect.midX, y: rect.midY)
        let picture = rect.insetBy(dx: 5, dy: 5)
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(ovalIn: picture).addClip()
        dim.withAlphaComponent(0.1).setFill()
        picture.fill()
        photo(picture)
        if !playing {
            NSColor.black.withAlphaComponent(0.16).setFill()
            picture.fill()
        }
        NSColor.black.withAlphaComponent(0.55).setFill()
        if !playing || hovered {
            NSBezierPath(ovalIn: NSRect(x: mid.x-24, y: mid.y-24, width: 48, height: 48)).fill()
            if downloadState == 2 || (active && view.movie.image == nil) {
                hourglass(at: mid, color: .white)
            } else {
                symbol(downloadState == 3 ? "exclamationmark.circle" : playing ? "pause.fill" : "play.fill",
                       at: mid, color: .white)
            }
        }
        let time = active ? String(format: "%d:%02d", view.elapsed/60, view.elapsed%60) : detail
        let w = ceil((time as NSString).size(withAttributes: [.font: fonts.font(ofSize: 11.5)]).width) + 14
        let labelRect = NSRect(x: mid.x-w/2, y: picture.maxY-36, width: w, height: 20)
        NSColor.black.withAlphaComponent(0.55).setFill()
        NSBezierPath(roundedRect: labelRect, xRadius: 10, yRadius: 10).fill()
        label(time, in: labelRect.insetBy(dx: 6, dy: 3), color: .white, size: 11.5)
        NSGraphicsContext.restoreGraphicsState()
        if active {
            let track = NSBezierPath(ovalIn: rect.insetBy(dx: 2, dy: 2))
            track.lineWidth = 3
            dim.withAlphaComponent(0.35).setStroke()
            track.stroke()
            let arc = NSBezierPath()
            arc.appendArc(withCenter: mid, radius: rect.width/2-2, startAngle: -90,
                          endAngle: -90 + 360 * view.movie.progress)
            arc.lineWidth = 3
            accent.setStroke()
            arc.stroke()
        }
    }

    // TextKit owns the attachment metrics. HistoryText draws the visible
    // cells after glyphs, including when AppKit asks for an offscreen draw.
    override func draw(withFrame frame: NSRect, in controlView: NSView?) {}

    func paint(_ frame: NSRect, in view: HistoryText, slide: NSView? = nil, download: Int32 = 18) {
        let target: NSView = slide ?? view
        guard frame.intersects(target.visibleRect) else { return }
        rect = frame
        host = target
        waiting = 0
        defer { waits.removeLast(waits.count - waiting) }
        if kind == .video || kind == .note { movie = view.movie }
        if slide == nil { view.visibleCards.insert(self) }
        if view.autoDownload && downloadState == 1 && !requested {
            requested = true
            view.notify?(download, Int64(bitPattern: key))
        }
        requestPreview(in: target)
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        NSBezierPath(roundedRect: frame, xRadius: 8, yRadius: 8).addClip()
        if kind == .map { photo(frame); return }
        if kind == .note { note(view); return }
        defer { if auxiliary != 0 { badge(view) } }
        if kind == .audio && downloadState == 0 { audio(view); return }
        if kind == .sticker && (previewImage != nil || motion?.image != nil) {
            photo(frame)
            if downloadState == 0 { return }
        }
        dim.withAlphaComponent(0.045).setFill()
        frame.fill()
        let status = downloadState == 3 ? "arrow.clockwise" : "arrow.down.circle"
        if kind == .photo || kind == .video || kind == .gif || kind == .sticker {
            photo(frame)
            if kind == .video && downloadState == 0 {
                let box = NSRect(x: frame.maxX-33, y: frame.minY+5, width: 28, height: 28)
                NSColor.black.withAlphaComponent(0.48).setFill()
                NSBezierPath(ovalIn: box).fill()
                symbol("arrow.up.left.and.arrow.down.right", at: NSPoint(x: box.midX, y: box.midY), color: .white)
                let movie = view.movie
                if movie.key == key && frame.width > 115 {
                    let y = frame.maxY-16
                    NSColor.black.withAlphaComponent(0.55).setFill()
                    NSRect(x: frame.minX, y: frame.maxY-32, width: frame.width, height: 32).fill()
                    label(String(format: "%g×", movie.speed),
                          in: NSRect(x: frame.minX+7, y: y-8, width: 37, height: 16), color: .white, size: 12)
                    symbol(movie.muted ? "speaker.slash" : "speaker.wave.2",
                           at: NSPoint(x: frame.maxX-16, y: y), color: .white)
                    var track = NSRect(x: frame.minX+44, y: y-2, width: frame.width-76, height: 4)
                    NSColor.white.withAlphaComponent(0.45).setFill()
                    track.fill()
                    track.size.width *= movie.progress
                    NSColor.white.setFill()
                    track.fill()
                    if movie.playing { return }
                }
            }
            if downloadState != 0 || kind == .video || previewImage == nil {
                NSColor.black.withAlphaComponent(0.45).setFill()
                NSBezierPath(ovalIn: NSRect(x: frame.midX-20, y: frame.midY-20, width: 40, height: 40)).fill()
                let mid = NSPoint(x: frame.midX, y: frame.midY)
                if downloadState == 2 { hourglass(at: mid, color: .white) } else {
                    symbol(downloadState != 0 ? status : kind == .video ? "play.fill" : "photo", at: mid, color: .white)
                }
            }
            if (kind == .video && movie?.key != key) || kind == .gif || downloadState != 0 {
                let badge = NSRect(x: frame.minX+7, y: frame.maxY-26, width: 65, height: 19)
                NSColor.black.withAlphaComponent(0.48).setFill()
                NSBezierPath(roundedRect: badge, xRadius: 9, yRadius: 9).fill()
                label(detail, in: badge.insetBy(dx: 7, dy: 2), color: .white, size: 11)
            }
        } else {
            let hasImage = previewImage != nil && downloadState == 0
            if hasImage { photo(NSRect(x: frame.minX, y: frame.minY, width: frame.height, height: frame.height)) }
            else {
                accent.withAlphaComponent(0.20).setFill()
                NSBezierPath(ovalIn: NSRect(x: frame.minX+5, y: frame.midY-18, width: 36, height: 36)).fill()
                let mid = NSPoint(x: frame.minX+22, y: frame.midY)
                if downloadState == 2 { hourglass(at: mid, color: accent) } else {
                    symbol(downloadState != 0 ? status : kind == .link ? "link" : "doc.text", at: mid, color: accent)
                }
            }
            let inset = hasImage ? frame.height+10 : 49
            let file = kind == .file && downloadState == 0
            if file { symbol("arrow.up.right.square", at: NSPoint(x: frame.maxX-20, y: frame.midY), color: dim) }
            var line = NSRect(x: frame.minX+inset, y: frame.midY-(domain.isEmpty ? 18 : 28),
                              width: frame.width-inset-(file ? 40 : 8), height: 18)
            label(heading, in: line, color: ink, size: 13, bold: true)
            line.origin.y += 20
            label(detail, in: line, color: dim, size: 11.5)
            if !domain.isEmpty {
                line.origin.y += 18
                label(domain, in: line, color: dim, size: 11.5)
            }
        }
    }
}
