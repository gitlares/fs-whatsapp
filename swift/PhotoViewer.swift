import AppKit
import AVFoundation
import CoreText
import ImageIO

private var viewerAssociation: UInt8 = 0

/// Where a viewer comes from and goes back to: the message's attachment in the
/// chat, looked up when it is needed, or else the control that was clicked.
enum PreviewOrigin {
    struct Place {
        fileprivate weak var window: NSWindow?
        fileprivate weak var view: NSView?
        fileprivate let local, rect: NSRect
        fileprivate let size: NSSize
        fileprivate let time: Double
        let image: CGImage?

        /// In window coordinates. A control that is gone still has its place
        /// until the window changes size.
        var current: NSRect? {
            guard let window else { return nil }
            if let view, view.window === window { return view.convert(local, to: nil) }
            return size == window.frame.size ? rect : nil
        }
    }
    static weak var history: HistoryText? { didSet { watch() } }
    private static var clicked: Place?
    private static var monitor: Any?

    static func mark(_ view: NSView, _ rect: NSRect, _ image: CGImage?) {
        guard let window = view.window else { return }
        clicked = Place(window: window, view: view, local: rect, rect: view.convert(rect, to: nil),
                        size: window.frame.size, time: CACurrentMediaTime(), image: image)
    }

    /// The last click, for the viewer it opens and only once.
    static func take(in window: NSWindow) -> Place? {
        defer { clicked = nil }
        guard let place = clicked, place.window === window, CACurrentMediaTime()-place.time < 1,
              !place.rect.isEmpty else { return nil }
        return place
    }

    static func locate(_ row: UInt64, _ card: Int, in window: NSWindow) -> NSRect? {
        guard let history, history.window === window, let rect = history.mediaFrame(row, card: card) else { return nil }
        return history.convert(rect, to: nil)
    }

    // The info panel, staged files and stickers open viewers too. A control
    // gives its own frame, anything larger the point under the pointer.
    private static func watch() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .keyDown]) { event in
            clicked = nil
            if event.type == .leftMouseDown, let root = event.window?.contentView {
                let view = root.hitTest(root.superview?.convert(event.locationInWindow, from: nil) ?? event.locationInWindow)
                if let view, view.bounds.width <= 400, view.bounds.height <= 400 {
                    mark(view, view.bounds, nil)
                } else {
                    let point = root.convert(event.locationInWindow, from: nil)
                    mark(root, NSRect(x: point.x-20, y: point.y-20, width: 40, height: 40), nil)
                }
            }
            return event
        }
    }
}

/// The motion every viewer shares. Each one starts from what is on screen, so
/// closing while it still opens never jumps.
enum PreviewMotion {
    static var still: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    /// `frame` at the size and place of `target`, or a step back without one.
    static func folded(_ layer: CALayer, _ frame: NSRect, _ target: NSRect?) -> CATransform3D {
        let to = target ?? frame
        let scale = target == nil ? 0.88 : min(1, max(0.08, to.width/max(1, frame.width)))
        // NSView layers normally turn about their corner, not their middle.
        let dx = to.midX-frame.midX + (0.5-layer.anchorPoint.x)*frame.width*(1-scale)
        let dy = to.midY-frame.midY + (0.5-layer.anchorPoint.y)*frame.height*(1-scale)
        return CATransform3DConcat(CATransform3DMakeScale(scale, scale, 1), CATransform3DMakeTranslation(dx, dy, 0))
    }

    static func fade(_ layer: CALayer?, from: Float, to: Float, _ seconds: Double = 0.18) {
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = from
        fade.toValue = to
        fade.duration = seconds
        fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
        layer?.opacity = to
        layer?.add(fade, forKey: "fade")
    }

    static func grow(_ layer: CALayer?, _ frame: NSRect, from target: NSRect?) {
        guard let layer else { return }
        fade(layer, from: 0, to: 1, 0.14)
        guard !still else { return }
        spring(layer, folded(layer, frame, target), CATransform3DIdentity, 0.34)
    }

    static func shrink(_ layer: CALayer?, _ frame: NSRect, to target: NSRect?) {
        guard let layer else { return }
        let shown = layer.presentation()
        fade(layer, from: shown?.opacity ?? layer.opacity, to: 0, 0.2)
        guard !still else { return }
        spring(layer, shown?.transform ?? CATransform3DIdentity, folded(layer, frame, target), 0.24)
    }

    private static func spring(_ layer: CALayer, _ from: CATransform3D, _ to: CATransform3D, _ seconds: Double) {
        let spring = CASpringAnimation(perceptualDuration: seconds, bounce: 0)
        spring.keyPath = "transform"
        spring.fromValue = from
        spring.toValue = to
        spring.duration = min(spring.settlingDuration, seconds*2)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.transform = to
        CATransaction.commit()
        layer.add(spring, forKey: "preview")
    }
}

@_cdecl("fs_photo_viewer")
public func showNativePhoto(_ raw: UnsafeMutableRawPointer, _ frame: UnsafePointer<FSPhotoFrame>?,
                            _ notify: @escaping FSPhotoNotify) {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let previous = objc_getAssociatedObject(host, &viewerAssociation) as? PhotoViewer
    guard let frame, let window = host.window else {
        if let previous {
            let responder = host.window?.firstResponder as? NSView
            if responder === previous || responder?.isDescendant(of: previous) == true { host.window?.makeFirstResponder(host) }
            previous.leave()
            objc_setAssociatedObject(host, &viewerAssociation, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
        return
    }
    let viewer = previous ?? PhotoViewer()
    if previous == nil {
        objc_setAssociatedObject(host, &viewerAssociation, viewer, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        host.addSubview(viewer, positioned: .above, relativeTo: nil)
        window.makeFirstResponder(viewer)
    }
    if viewer.frame != host.bounds { viewer.frame = host.bounds }
    viewer.apply(frame.pointee, notify)
    if previous == nil { viewer.enter(from: PreviewOrigin.take(in: window), in: window) }
}

// One job per visible picture. Cancellation also suppresses delivery after a
// thumbnail has left the viewport or another photo has replaced the first.
final class PhotoRequest {
    private static let queue: OperationQueue = {
        let q = OperationQueue()
        q.maxConcurrentOperationCount = 2
        q.qualityOfService = .userInitiated
        return q
    }()
    private let job = BlockOperation()
    deinit { job.cancel() }

    init(path: String, data: Data? = nil, limit: Int, completion: @escaping (CGImage?, CGSize) -> Void) {
        job.addExecutionBlock { [weak job] in
            guard job?.isCancelled == false else { return }
            let source: CGImageSource?
            if let data { source = CGImageSourceCreateWithData(data as CFData, nil) }
            else { source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil) }
            var original = CGSize.zero
            let image = source.flatMap { source -> CGImage? in
                guard let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
                      let w = props[kCGImagePropertyPixelWidth] as? Int,
                      let h = props[kCGImagePropertyPixelHeight] as? Int, w > 0, h > 0 else { return nil }
                let rotated = (props[kCGImagePropertyOrientation] as? Int ?? 1) >= 5
                original = rotated ? CGSize(width: h, height: w) : CGSize(width: w, height: h)
                let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: limit,
                    kCGImageSourceShouldCacheImmediately: true]
                return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
            }
            DispatchQueue.main.async { [weak job, original] in
                guard job?.isCancelled == false else { return }
                completion(image, original)
            }
        }
        Self.queue.addOperation(job)
    }
}

private class PhotoPlane: NSView {
    override var isFlipped: Bool { true }
}

final class PhotoHeading: NSView {
    private let label = NSTextField(labelWithString: "")
    private var textWidth: CGFloat = 0
    private var rightToLeft = false
    private var reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        label.wantsLayer = true
        label.font = .systemFont(ofSize: 14, weight: .semibold)
        label.maximumNumberOfLines = 1
        label.lineBreakMode = .byTruncatingTail
        label.setAccessibilityElement(false)
        addSubview(label)
        NSWorkspace.shared.notificationCenter.addObserver(self, selector: #selector(motionPreferenceChanged(_:)),
            name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    deinit { NSWorkspace.shared.notificationCenter.removeObserver(self) }

    func update(title: String, color: NSColor, frame: NSRect) {
        let changed = title != label.stringValue
        let resized = frame.size != self.frame.size
        if self.frame != frame { self.frame = frame }
        if label.textColor != color { label.textColor = color }
        if changed {
            label.stringValue = title
            toolTip = title
            textWidth = ceil(label.intrinsicContentSize.width)
            rightToLeft = Self.beginsRightToLeft(title)
        }
        if changed || resized { layoutTitle() }
    }

    // The first strong letter determines the reading edge, even when a
    // filename ends with an extension in a different script.
    private static func beginsRightToLeft(_ title: String) -> Bool {
        let firstLine = title.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
        guard let index = firstLine.rangeOfCharacter(from: .letters)?.lowerBound else { return false }
        let offset = index.utf16Offset(in: firstLine)
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: firstLine) as CFAttributedString)
        guard let runs = CTLineGetGlyphRuns(line) as? [CTRun] else { return false }
        return runs.contains { run in
            let range = CTRunGetStringRange(run)
            return offset >= range.location && offset < range.location + range.length
                && CTRunGetStatus(run).contains(.rightToLeft)
        }
    }

    @objc private func motionPreferenceChanged(_ notification: Notification) {
        useReducedMotion(NSWorkspace.shared.accessibilityDisplayShouldReduceMotion)
    }

    func useReducedMotion(_ enabled: Bool) {
        guard enabled != reduceMotion else { return }
        reduceMotion = enabled
        layoutTitle()
    }

    private func layoutTitle() {
        let width = bounds.width
        let overflow = textWidth - width
        // Keep the text layer's backing store bounded for oversized titles.
        let pixelWidth = textWidth * (window?.backingScaleFactor ?? 2)
        let scrolling = !reduceMotion && width > 0 && overflow > 0 && pixelWidth <= 8192
        let start = scrolling && rightToLeft ? -overflow : 0
        let lineWidth = scrolling ? textWidth : width
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        label.layer?.removeAnimation(forKey: "titleScroll")
        label.alignment = rightToLeft ? .right : .left
        label.frame = NSRect(x: start, y: 0, width: lineWidth, height: bounds.height)
        CATransaction.commit()
        guard scrolling, let line = label.layer else { return }
        let rest = 3.0
        let travel = Double(overflow) / 40.0
        let cycle = 2 * (rest + travel)
        let distance = Double(rightToLeft ? overflow : -overflow)
        let ease = CAMediaTimingFunction(controlPoints: 1.0/3.0, 0, 2.0/3.0, 1)
        let linear = CAMediaTimingFunction(name: .linear)
        let animation = CAKeyframeAnimation(keyPath: "transform.translation.x")
        animation.values = [0, 0, distance, distance, 0].map { NSNumber(value: $0) }
        animation.keyTimes = [0, rest, rest + travel, 2 * rest + travel, cycle]
            .map { NSNumber(value: $0 / cycle) }
        animation.timingFunctions = [linear, ease, linear, ease]
        animation.duration = cycle
        animation.beginTime = line.convertTime(CACurrentMediaTime(), from: nil)
        animation.repeatCount = .infinity
        line.add(animation, forKey: "titleScroll")
    }
}

private class PhotoButton: NSButton {
    override var acceptsFirstResponder: Bool { true }
    override func keyDown(with event: NSEvent) {
        if let owner = target as? PhotoViewer { owner.keyDown(with: event) }
        else { super.keyDown(with: event) }
    }
}

private func videoPoster(_ path: String, side: CGFloat) -> AVAssetImageGenerator {
    let asset = AVURLAsset(url: URL(fileURLWithPath: path), options: [
        AVURLAssetReferenceRestrictionsKey: AVAssetReferenceRestrictions.forbidAll.rawValue
    ])
    let generator = AVAssetImageGenerator(asset: asset)
    generator.maximumSize = CGSize(width: side, height: side)
    generator.appliesPreferredTrackTransform = true
    return generator
}

private final class PhotoTile: PhotoButton {
    let key: UInt64
    private var loader: PhotoRequest?
    private var poster: AVAssetImageGenerator?
    deinit { poster?.cancelAllCGImageGeneration() }

    private var tracking: NSTrackingArea?
    private var over = false
    private var selected = false
    private let square = CALayer()
    private let badge = CALayer()

    init(_ item: FSPhotoTile, index: Int, label: String, owner: PhotoViewer) {
        key = item.key
        super.init(frame: .zero)
        isBordered = false
        title = ""
        target = owner
        action = #selector(PhotoViewer.pick(_:))
        setAccessibilityLabel("\(label) \(index + 1)")
        wantsLayer = true
        square.contentsGravity = .resizeAspectFill
        square.cornerRadius = 6
        square.masksToBounds = true
        square.backgroundColor = NSColor.secondaryLabelColor.withAlphaComponent(0.12).cgColor
        layer?.addSublayer(square)
        let video = item.video != 0
        badge.contents = NSImage(systemSymbolName: video ? "play.circle.fill" : "photo", accessibilityDescription: nil)
        badge.contentsGravity = .resizeAspect
        layer?.addSublayer(badge)
        let data = item.bytes.flatMap { item.len > 0 ? Data(bytes: $0, count: item.len) : nil }
        guard data != nil || item.path.len > 0 else { return }
        let path = item.path.string
        if video && data == nil {
            // A downloaded clip may have arrived without a WhatsApp poster.
            let generator = videoPoster(path, side: 160)
            poster = generator
            generator.generateCGImageAsynchronously(for: .zero) { [weak self] image, _, _ in
                DispatchQueue.main.async { [weak self] in self?.square.contents = image }
            }
        } else {
            loader = PhotoRequest(path: path, data: data, limit: 160) { [weak self] image, _ in
                self?.square.contents = image
                self?.badge.isHidden = !video && image != nil
            }
        }
    }
    required init?(coder: NSCoder) { fatalError() }

    func configure(selected: Bool, tint: NSColor) {
        square.borderColor = tint.cgColor
        let initial = square.bounds.isEmpty
        guard initial || selected != self.selected else { return }
        self.selected = selected
        setAccessibilityValue(selected)
        resize(animate: !initial)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                                  owner: self)
        tracking = area
        addTrackingArea(area)
    }
    override func mouseEntered(with event: NSEvent) { over = true; resize(animate: true) }
    override func mouseExited(with event: NSEvent) { over = false; resize(animate: true) }

    private func resize(animate: Bool) {
        let side: CGFloat = over ? 66 : selected ? 62 : 50
        let center = CGPoint(x: 35, y: over ? 34 : 39)
        CATransaction.begin()
        CATransaction.setDisableActions(!animate || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion)
        CATransaction.setAnimationDuration(0.16)
        CATransaction.setAnimationTimingFunction(CAMediaTimingFunction(name: .easeInEaseOut))
        square.bounds = CGRect(x: 0, y: 0, width: side, height: side)
        square.position = center
        square.borderWidth = selected ? 2 : 0
        badge.frame = CGRect(x: center.x-10, y: center.y-10, width: 20, height: 20)
        CATransaction.commit()
    }
}

// The Rust player owns decoding, audio and timing. The viewer only holds
// the currently displayed buffer. Never give the video path to ImageIO.
private final class ViewerPlayer: PhotoPlane {
    private let display = CALayer()
    private var retained: CVPixelBuffer?
    private var serial: UInt64 = 0
    private var aspect: CGFloat = 16/9
    private let bar = PhotoPlane()
    private let toggle = PhotoButton()
    private let mute = PhotoButton()
    private let speed = PhotoButton()
    private let close = PhotoButton()
    private let clock = NSTextField(labelWithString: "")
    private let seek = NSSlider()
    private let center = PhotoButton()
    private let spinner = NSProgressIndicator()
    private let notice = NSTextField(labelWithString: "")
    private var poster: CGImage?
    private var generator: AVAssetImageGenerator?
    deinit { generator?.cancelAllCGImageGeneration() }
    private var request: PhotoRequest?
    private weak var owner: PhotoViewer?
    private var enabled = false
    #if FS_WHATS_DEMO
    private var verify = ProcessInfo.processInfo.environment["FS_WHATS_NATIVE_HISTORY_TEST"] == "viewer-motion"
    #endif
    var controls: [NSControl] {
        if !center.isHidden { return [center] }
        return bar.isHidden ? [] : [toggle, seek, speed, mute, close].filter { !$0.isHidden }
    }

    init(owner: PhotoViewer) {
        self.owner = owner
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 8
        layer?.masksToBounds = true
        layer?.backgroundColor = NSColor.black.withAlphaComponent(0.12).cgColor
        display.masksToBounds = true
        layer?.addSublayer(display)
        bar.appearance = NSAppearance(named: .darkAqua)
        bar.wantsLayer = true
        bar.layer?.backgroundColor = NSColor.black.withAlphaComponent(0.59).cgColor
        addSubview(bar)
        for (button, tag) in [(toggle,20), (mute,21), (speed,22), (close,0), (center,20)] {
            button.tag = tag
            button.target = owner
            button.action = #selector(PhotoViewer.pressed(_:))
            button.isBordered = false
            button.title = ""
            button.contentTintColor = .white
            if button !== speed { button.imagePosition = .imageOnly }
            (button === center ? self : bar).addSubview(button)
        }
        center.wantsLayer = true
        center.layer?.cornerRadius = 32
        center.layer?.backgroundColor = NSColor.black.withAlphaComponent(0.24).cgColor
        speed.wantsLayer = true
        speed.layer?.cornerRadius = 9
        speed.layer?.backgroundColor = NSColor.white.withAlphaComponent(0.16).cgColor
        clock.textColor = .white
        clock.font = .monospacedDigitSystemFont(ofSize: 11.5, weight: .medium)
        bar.addSubview(clock)
        seek.minValue = 0
        seek.maxValue = 1
        seek.controlSize = .small
        seek.isContinuous = false
        seek.target = self
        seek.action = #selector(seekTo)
        bar.addSubview(seek)
        addSubview(notice)
        notice.textColor = .systemRed
        notice.alignment = .center
        notice.lineBreakMode = .byTruncatingTail
        spinner.style = .spinning
        spinner.isDisplayedWhenStopped = false
        addSubview(spinner)
    }
    required init?(coder: NSCoder) { fatalError() }

    @objc private func seekTo() { owner?.emit(23, 0, seek.doubleValue) }

    override func mouseDown(with event: NSEvent) {
        guard enabled else { return }
        if event.clickCount > 1 { owner?.emit(0) }
        else { owner?.emit(20) }
    }

    private func symbol(_ button: NSButton, _ name: String, _ title: String) {
        if button.identifier?.rawValue != name {
            button.identifier = NSUserInterfaceItemIdentifier(name)
            button.image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: button === center ? 24 : 15, weight: .regular))
        }
        if title != button.toolTip {
            button.toolTip = title
            button.setAccessibilityLabel(title)
        }
    }

    private func paint(_ contents: Any?) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        display.contentsGravity = serial == 0 ? .resizeAspectFill : .resize
        display.contents = contents
        CATransaction.commit()
    }

    /// The chat's thumbnail stands in until the poster or a frame arrives.
    func setStill(_ image: CGImage) {
        guard serial == 0, poster == nil else { return }
        aspect = CGFloat(image.width) / CGFloat(max(1, image.height))
        paint(image)
    }

    private func setPoster(_ image: CGImage?) {
        poster = image
        if serial == 0 { paint(image) }
    }

    private func present(_ movie: FSHMovie) {
        guard serial != movie.serial else { return }
        serial = movie.serial
        retained = nil
        if let ptr = movie.surface {
            let buffer = Unmanaged<CVPixelBuffer>.fromOpaque(ptr).takeUnretainedValue()
            if CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA,
               let surface = CVPixelBufferGetIOSurface(buffer)?.takeUnretainedValue() {
                retained = buffer
                aspect = CGFloat(CVPixelBufferGetWidth(buffer)) / CGFloat(CVPixelBufferGetHeight(buffer))
                paint(surface)
                return
            }
        }
        if let cg = HistoryMovie.frame(movie)?.cgImage(forProposedRect: nil, context: nil, hints: nil) {
            aspect = CGFloat(cg.width) / CGFloat(cg.height)
            paint(cg)
        } else {
            paint(poster)
        }
    }

    func apply(_ f: FSPhotoFrame, stage: NSRect, changed: Bool) {
        guard let labels = f.labels else { return }
        let movie = f.movie
        if changed {
            request = nil
            retained = nil
            serial = 0
            aspect = 16/9
            poster = nil
            paint(nil)
            generator?.cancelAllCGImageGeneration()
            generator = nil
        }
        // A motion clip has its own still. For ordinary videos prefer the
        // supplied thumbnail, even if it arrived after the viewer opened.
        if request == nil && generator == nil && poster == nil {
            if f.motion == 2 && f.path.len > 0 {
                request = PhotoRequest(path: f.path.string, limit: 1280) { [weak self] image, _ in
                    self?.setPoster(image)
                }
            } else if f.selected >= f.first, f.selected - f.first < f.length, let tiles = f.tiles {
                let item = tiles[f.selected - f.first]
                if let bytes = item.bytes, item.len > 0 {
                    request = PhotoRequest(path: "", data: Data(bytes: bytes, count: item.len), limit: 720) {
                        [weak self] image, _ in self?.setPoster(image)
                    }
                }
            }
            if request == nil && f.path.len > 0 && movie.key == 0 {
                let job = videoPoster(f.path.string, side: 720)
                generator = job
                job.generateCGImageAsynchronously(for: .zero) { [weak self, weak job] image, _, _ in
                    DispatchQueue.main.async { [weak self, weak job] in
                        guard let self, let job, self.generator === job else { return }
                        self.setPoster(image)
                        if image != nil { self.generator = nil }
                    }
                }
            }
        }
        present(movie)
        let width = min(stage.width, stage.height * aspect)
        let height = width/aspect
        let target = NSRect(x: stage.midX-width/2, y: stage.midY-height/2, width: width, height: height)
        let active = movie.key != 0
        if frame != target {
            frame = target
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            display.frame = bounds
            CATransaction.commit()
            center.frame = NSRect(x: bounds.midX-32, y: bounds.midY-32, width: 64, height: 64)
            spinner.frame = NSRect(x: bounds.midX-14, y: bounds.midY-14, width: 28, height: 28)
            notice.frame = NSRect(x: 6, y: height-36, width: max(1,width-12), height: 24)
            bar.frame = NSRect(x: 0, y: height-32, width: width, height: 32)
            toggle.frame = NSRect(x: 4, y: 2, width: 28, height: 28)
            close.frame = NSRect(x: width-32, y: 2, width: 28, height: 28)
            mute.frame = NSRect(x: width-64, y: 2, width: 28, height: 28)
            speed.frame = NSRect(x: width-110, y: 7, width: 42, height: 18)
            speed.isHidden = width < 146
            mute.isHidden = width < 101
            clock.isHidden = width < 310
            clock.frame = NSRect(x: 36, y: 8, width: 110, height: 17)
            let x: CGFloat = clock.isHidden ? 36 : 148
            seek.frame = NSRect(x: x, y: 6, width: max(1,width-x-117), height: 20)
            seek.isHidden = seek.frame.width < 24
        }
        let waiting = f.downloading != 0 || (active && movie.serial == 0)
        enabled = f.downloading == 0
        bar.isHidden = !active
        center.isHidden = active || waiting
        notice.stringValue = f.error.string
        notice.isHidden = notice.stringValue.isEmpty
        if waiting { spinner.startAnimation(nil) } else { spinner.stopAnimation(nil) }
        let missing = f.path.len == 0 && f.unreadable == 0
        symbol(center, missing ? "arrow.down.to.line" : "play", labels[missing ? 23 : 17].string)
        center.contentTintColor = historyColor(f.ink)
        guard active else { return }
        symbol(toggle, movie.playing != 0 ? "pause.fill" : "play.fill", labels[movie.playing != 0 ? 18 : 17].string)
        symbol(mute, movie.muted != 0 ? "speaker.slash" : "speaker.wave.2", labels[movie.muted != 0 ? 20 : 19].string)
        symbol(close, "arrow.down.right.and.arrow.up.left", labels[22].string)
        speed.attributedTitle = NSAttributedString(string: String(format: "%g×", movie.speed),
            attributes: [.foregroundColor: NSColor.white, .font: NSFont.systemFont(ofSize: 12, weight: .medium)])
        speed.toolTip = labels[21].string
        speed.setAccessibilityLabel(speed.toolTip)
        clock.stringValue = f.time.string
        seek.setAccessibilityLabel(labels[26].string)
        seek.trackFillColor = historyColor(f.accent)
        if seek.cell?.isHighlighted != true { seek.doubleValue = Double(movie.progress) }
        #if FS_WHATS_DEMO
        if verify && movie.serial > 0 && movie.progress > 0.18 && movie.playing != 0 {
            verify = false
            NSLog("history: viewer frame=%d surface=%d progress=%.3f",
                  display.contents == nil ? 0 : 1, retained == nil ? 0 : 1, movie.progress)
            owner?.emit(20)
        }
        #endif
    }
}


final class PhotoViewer: NSView {
    private var player: ViewerPlayer?
    private let motion = PhotoButton()
    private let action = PhotoButton()
    private let notice = NSTextField(labelWithString: "")
    private let placeholder = NSImageView()
    private var unreadable = false
    private var canZoom: Bool { player == nil && !path.isEmpty && !unreadable }
    private var send: FSPhotoNotify?
    private var token: UInt64 = 0
    private let viewport = CALayer()
    private let picture = CALayer()
    private var source = NSSize.zero
    private var request: PhotoRequest?
    private var loaded = 0
    private var path = ""
    private var fit = true
    private var scale: CGFloat = 1
    private var reported: CGFloat = 0
    private var pan = NSPoint.zero
    private var anchor: NSPoint?
    private var centerOnAnchor = false
    private var drag: NSPoint?
    private var tracking: NSTrackingArea?
    private let heading = PhotoHeading()
    private var tools = [NSButton]()
    private let strip = NSScrollView()
    private let row = PhotoPlane()
    private let tray: NSView
    private var tiles = [Int: PhotoTile]()
    private var count = 0
    private var selected = -1
    private var page = 0
    private var requestedPage = -1
    private var applying = false
    private var stage = NSRect.zero
    private var background = NSColor.windowBackgroundColor
    private var lastWidth: CGFloat = 0
    // The picture on its way from the chat or back to it.
    private var flight: CALayer?
    private(set) var landing: NSRect?
    private var leg = 0
    var flying: Bool { flight != nil }
    private var message: UInt64 = 0
    private var card = -1
    private var clicked: PreviewOrigin.Place?
    private var arriving = false
    private var leaving = false

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    init() {
        if #available(macOS 26, *) {
            let glass = NSGlassEffectView()
            glass.cornerRadius = 24
            glass.contentView = strip
            tray = glass
        } else {
            let material = NSVisualEffectView()
            material.material = .popover
            material.blendingMode = .withinWindow
            material.wantsLayer = true
            material.layer?.cornerRadius = 24
            material.layer?.masksToBounds = true
            material.addSubview(strip)
            tray = material
        }
        super.init(frame: .zero)
        autoresizingMask = [.width, .height]
        wantsLayer = true
        viewport.masksToBounds = true
        viewport.addSublayer(picture)
        layer?.addSublayer(viewport)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        addSubview(heading)
        for button in [motion, action] {
            button.target = self
            button.action = #selector(pressed(_:))
            button.isHidden = true
            addSubview(button)
        }
        motion.tag = 24
        motion.title = ""
        motion.isBordered = false
        motion.imagePosition = .imageOnly
        action.bezelStyle = .rounded
        notice.alignment = .center
        notice.lineBreakMode = .byTruncatingTail
        notice.isHidden = true
        addSubview(notice)
        placeholder.imageScaling = .scaleProportionallyUpOrDown
        placeholder.isHidden = true
        placeholder.wantsLayer = true
        addSubview(placeholder)
        let names = ["xmark", "arrow.up.right.square", "square.on.square", "plus", "", "minus", "pencil",
                     "arrowshape.turn.up.left", "face.smiling", "arrowshape.turn.up.right", "arrow.down.to.line",
                     "bubble.left", "chevron.left", "chevron.right"]
        for (i, name) in names.enumerated() {
            let button = PhotoButton(title: "", target: self, action: #selector(pressed(_:)))
            button.tag = i
            button.isBordered = false
            if i == 4 {
                button.font = .systemFont(ofSize: 12.5, weight: .medium)
                button.wantsLayer = true
                button.layer?.cornerRadius = 15
            } else {
                button.image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?
                    .withSymbolConfiguration(.init(pointSize: 16, weight: .regular))
                button.imagePosition = .imageOnly
            }
            addSubview(button)
            tools.append(button)
        }
        strip.drawsBackground = false
        strip.borderType = .noBorder
        strip.hasHorizontalScroller = true
        strip.scrollerStyle = .overlay
        strip.autohidesScrollers = true
        strip.documentView = row
        strip.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(scrolled),
            name: NSView.boundsDidChangeNotification, object: strip.contentView)
        addSubview(tray)
    }
    required init?(coder: NSCoder) { fatalError() }

    fileprivate func emit(_ kind: Int, _ key: UInt64 = 0, _ factor: Double = 0) {
        send?(token, Int32(kind), key, factor)
    }
    @objc fileprivate func pressed(_ button: NSButton) { emit(button.tag) }
    @objc fileprivate func pick(_ tile: PhotoTile) { emit(14, tile.key) }

    private func load(_ limit: Int) {
        guard limit > loaded else { return }
        loaded = limit
        request = PhotoRequest(path: path, limit: limit) { [weak self] cg, original in
            guard let self else { return }
            guard let cg else {
                if self.picture.contents == nil {
                    self.land()
                    self.unreadable = true
                    self.action.isHidden = false
                    self.notice.isHidden = false
                    self.tools[2...6].forEach { $0.isHidden = true }
                }
                return
            }
            self.source = original
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            self.picture.contents = cg
            CATransaction.commit()
            self.updateScale()
            self.positionPicture()
            self.fly(cg)
            self.arrive()
        }
    }

    private var chrome: [NSView] { subviews.filter { $0 !== player } }

    /// What moves when no picture can fly: the clip, the empty state or the photo.
    private var subject: (layer: CALayer?, frame: NSRect) {
        if let player { return (player.layer, player.frame) }
        if !placeholder.isHidden { return (placeholder.layer, placeholder.frame) }
        return (viewport, viewport.frame)
    }

    private func shade(from: CGColor?, to: CGColor) {
        let shade = CABasicAnimation(keyPath: "backgroundColor")
        shade.fromValue = from
        shade.toValue = to
        shade.duration = 0.18
        layer?.backgroundColor = to
        layer?.add(shade, forKey: "shade")
    }

    /// The attachment on screen now, in this view, whichever one it is.
    private func home() -> NSRect? {
        guard let window else { return nil }
        return (PreviewOrigin.locate(message, card, in: window) ?? clicked?.current).map { convert($0, from: nil) }
    }

    /// Hold the clicked picture where it was until the file is decoded.
    fileprivate func enter(from place: PreviewOrigin.Place?, in window: NSWindow) {
        clicked = place
        if let image = place?.image { player?.setStill(image) }
        shade(from: background.withAlphaComponent(0).cgColor, to: background.cgColor)
        chrome.forEach { PreviewMotion.fade($0.layer, from: 0, to: 1) }
        let rect = home()
        guard !PreviewMotion.still, let rect, player == nil, !path.isEmpty, !unreadable else {
            // An undecoded photo has nothing to show yet.
            arriving = player == nil && !path.isEmpty && !unreadable && picture.contents == nil
            if !arriving { PreviewMotion.grow(subject.layer, subject.frame, from: rect) }
            return
        }
        let moving = CALayer()
        moving.contents = place?.image
        moving.contentsGravity = .resizeAspectFill
        moving.masksToBounds = true
        moving.cornerRadius = 7
        moving.frame = rect
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.opacity = 0
        layer?.insertSublayer(moving, above: viewport)
        CATransaction.commit()
        flight = moving
        if let contents = picture.contents { fly(contents as! CGImage) }
    }

    private func arrive() {
        guard arriving, !leaving else { return }
        arriving = false
        PreviewMotion.grow(viewport, viewport.frame, from: nil)
    }

    private func fly(_ image: CGImage) {
        guard let flight, landing == nil, !leaving else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        flight.contents = image
        CATransaction.commit()
        steer()
    }

    private func steer() {
        guard let flight, !leaving else { return }
        landing = imageRect
        leg += 1
        CATransaction.begin()
        // Changing course finishes the previous leg, not the flight.
        CATransaction.setCompletionBlock { [weak self, leg] in
            if let self, self.leg == leg, !self.leaving { self.land() }
        }
        move(flight, to: imageRect, radius: 0, seconds: 0.34)
        CATransaction.commit()
    }

    private func move(_ layer: CALayer, to rect: NSRect, radius: CGFloat, seconds: Double) {
        let now = layer.presentation() ?? layer
        for (key, from, to) in [
            ("position", NSValue(point: now.position), NSValue(point: NSPoint(x: rect.midX, y: rect.midY))),
            ("bounds", NSValue(rect: now.bounds), NSValue(rect: NSRect(origin: .zero, size: rect.size))),
            ("cornerRadius", now.cornerRadius as NSNumber, radius as NSNumber)] as [(String, NSValue, NSValue)] {
            let spring = CASpringAnimation(perceptualDuration: seconds, bounce: 0)
            spring.keyPath = key
            spring.fromValue = from
            spring.toValue = to
            spring.duration = min(spring.settlingDuration, seconds*2)
            layer.add(spring, forKey: key)
        }
        CATransaction.setDisableActions(true)
        layer.frame = rect
        layer.cornerRadius = radius
    }

    private func land() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.opacity = 1
        flight?.removeFromSuperlayer()
        CATransaction.commit()
        flight = nil
        landing = nil
    }

    /// The chat is already back underneath. Return the picture to its bubble,
    /// wherever it is now, or step back when it is out of view.
    fileprivate func leave() {
        send = nil
        leaving = true
        request = nil
        setAccessibilityHidden(true)
        guard window?.isVisible == true else { removeFromSuperview(); return }
        let rect = home()
        CATransaction.begin()
        CATransaction.setCompletionBlock { self.removeFromSuperview() }
        chrome.forEach { PreviewMotion.fade($0.layer, from: $0.layer?.presentation()?.opacity ?? 1, to: 0) }
        shade(from: layer?.presentation()?.backgroundColor ?? background.cgColor,
              to: background.withAlphaComponent(0).cgColor)
        if let rect, player == nil, !PreviewMotion.still, let contents = flight?.contents ?? picture.contents {
            let moving = flight ?? CALayer()
            if flight == nil {
                moving.contents = contents
                moving.contentsGravity = .resizeAspectFill
                moving.masksToBounds = true
                moving.frame = imageRect
                layer?.insertSublayer(moving, above: viewport)
                flight = moving
            }
            move(moving, to: rect, radius: 7, seconds: 0.24)
            picture.opacity = 0
        } else {
            flight?.removeFromSuperlayer()
            PreviewMotion.shrink(subject.layer, subject.frame, to: rect)
        }
        CATransaction.commit()
    }

    override func hitTest(_ point: NSPoint) -> NSView? { leaving ? nil : super.hitTest(point) }

    override func menu(for event: NSEvent) -> NSMenu? {
        let menu = NSMenu()
        for tag in [2, 10, 9, 7, 1] where !tools[tag].isHidden {
            let item = NSMenuItem(title: tools[tag].toolTip ?? "", action: #selector(chosen(_:)), keyEquivalent: "")
            item.tag = tag
            item.target = self
            item.image = tools[tag].image
            menu.addItem(item)
        }
        return menu.items.isEmpty ? nil : menu
    }
    @objc private func chosen(_ item: NSMenuItem) { emit(item.tag) }

    private var fitScale: CGFloat {
        guard source.width > 0, source.height > 0 else { return 1 }
        return min(1, stage.width/source.width, stage.height/source.height)
    }

    private var imageRect: NSRect {
        let size = NSSize(width: source.width*scale, height: source.height*scale)
        return NSRect(x: stage.midX-size.width/2+pan.x, y: stage.midY-size.height/2+pan.y,
                      width: size.width, height: size.height)
    }

    private func clampPan() {
        let dx = max(0, (source.width*scale-stage.width)/2)
        let dy = max(0, (source.height*scale-stage.height)/2)
        pan.x = min(dx, max(-dx, pan.x))
        pan.y = min(dy, max(-dy, pan.y))
    }

    private func updateScale(zoom: CGFloat? = nil) {
        if fit {
            scale = fitScale
            pan = .zero
            if source.width > 0 && reported != scale {
                reported = scale
                emit(16, 0, scale)
            }
        } else if let zoom, zoom != scale {
            let center = anchor ?? NSPoint(x: stage.midX, y: stage.midY)
            let old = imageRect
            let factor = zoom / scale
            if centerOnAnchor {
                pan.x = (old.midX-center.x)*factor
                pan.y = (old.midY-center.y)*factor
            } else {
                pan.x += (center.x-old.midX)*(1-factor)
                pan.y += (center.y-old.midY)*(1-factor)
            }
            scale = zoom
        }
        if zoom != nil {
            anchor = nil
            centerOnAnchor = false
        }
        clampPan()
        let pixels = window?.backingScaleFactor ?? 2
        let side = source.width == 0 ? max(stage.width, stage.height) : max(source.width, source.height)*min(1,scale)
        let limit = min(4096, ceil(side * pixels / 256)*256)
        if loaded == 0 || (limit > CGFloat(loaded) && max(source.width,source.height) > CGFloat(loaded)) {
            load(max(256, Int(limit)))
        }
    }

    // Let Core Animation composite the decoded CGImage directly. Avoid
    // another full-window bitmap, including while panning and zooming.
    private func positionPicture() {
        // The thumbnails can take their place while the photo is still flying:
        // steer it to the new spot. Zooming ends the flight where it belongs.
        if let landing, landing != imageRect {
            if fit { steer() } else { land() }
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer?.backgroundColor = background.cgColor
        viewport.frame = stage
        picture.frame = imageRect.offsetBy(dx: -stage.minX, dy: -stage.minY)
        CATransaction.commit()
    }

    func apply(_ f: FSPhotoFrame, _ notify: @escaping FSPhotoNotify) {
        applying = true
        defer { applying = false }
        send = notify
        let changed = token != f.token
        if changed {
            if flight != nil { land() }
            // The control that was clicked showed the first picture only.
            if token != 0, message != f.row || card != Int(f.card) { clicked = nil }
            token = f.token
            message = f.row
            card = Int(f.card)
            unreadable = f.unreadable != 0
            placeholder.image = nil
            anchor = nil
            centerOnAnchor = false
            if let responder = window?.firstResponder as? NSView, responder.isDescendant(of: self) {
                window?.makeFirstResponder(self)
            }
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            picture.contents = nil
            CATransaction.commit()
            requestedPage = -1
            request = nil
            path = f.path.string
            source = .zero
            pan = .zero
            drag = nil
            reported = 0
            loaded = 0
            scale = 1
        }
        let previous = imageRect
        let oldStage = stage
        let oldBackground = background
        let uiScale = CGFloat(max(0.1, f.scale))
        let size = NSSize(width: frame.width/uiScale, height: frame.height/uiScale)
        if bounds.size != size { bounds.size = size }
        let width = bounds.width
        let recenter = changed || f.selected != selected || count != f.count || lastWidth != width
        count = f.count
        selected = f.selected
        lastWidth = width
        page = f.first
        fit = f.fit != 0
        background = historyColor(f.background)
        stage = NSRect(x: 0, y: 56, width: width, height: max(1, bounds.height-56-(count > 1 ? 98 : 0)))
        let clip = f.clip != 0
        let pending = path.isEmpty && !unreadable
        if clip {
            if player == nil {
                let video = ViewerPlayer(owner: self)
                addSubview(video, positioned: .below, relativeTo: heading)
                player = video
            }
            player?.apply(f, stage: stage, changed: changed)
        } else if let video = player {
            video.removeFromSuperview()
            player = nil
        }
        viewport.isHidden = clip || pending
        if canZoom { updateScale(zoom: CGFloat(f.zoom)) }
        if changed || previous != imageRect || oldStage != stage || oldBackground != background {
            positionPicture()
        }
        guard let labels = f.labels else { return }
        action.isHidden = clip || (!pending && !unreadable)
        action.tag = pending ? 20 : 1
        action.isEnabled = f.downloading == 0
        action.title = labels[pending ? (action.isEnabled ? 23 : 27) : 25].string
        action.frame = NSRect(x: stage.midX-94, y: stage.midY+52, width: 188, height: 32)
        notice.stringValue = pending ? f.error.string : labels[24].string
        notice.frame = NSRect(x: 12, y: stage.midY+26, width: max(1,stage.width-24), height: 22)
        notice.textColor = .systemRed
        notice.isHidden = action.isHidden || notice.stringValue.isEmpty
        placeholder.isHidden = !pending || clip
        if !placeholder.isHidden {
            placeholder.frame = NSRect(x: stage.midX-60, y: stage.midY-98, width: 120, height: 120)
            if changed {
                placeholder.image = NSImage(systemSymbolName: "photo", accessibilityDescription: labels[15].string)
                if f.selected >= f.first, f.selected - f.first < f.length, let items = f.tiles {
                    let item = items[f.selected - f.first]
                    if let ptr = item.bytes, item.len > 0 {
                        request = PhotoRequest(path: "", data: Data(bytes: ptr, count: item.len), limit: 240) {
                            [weak self] image, _ in
                            if let image { self?.placeholder.image = NSImage(cgImage: image, size: .zero) }
                        }
                    }
                }
            }
        }
        let title = f.title.string
        if heading.toolTip != title { setAccessibilityLabel(title) }
        let left = 14 + CGFloat(f.lights)
        var x = width-14
        let secondary = historyColor(f.secondary)
        let compact = width-left < 565
        motion.isHidden = f.motion == 0
        motion.isEnabled = f.motion != 3
        if !motion.isHidden {
            motion.toolTip = f.motion_hint.string
            motion.setAccessibilityLabel(motion.toolTip)
            motion.contentTintColor = secondary
            motion.image = NSImage(systemSymbolName: f.motion == 2 ? "photo" : f.motion == 3 ? "hourglass" : "livephoto",
                                   accessibilityDescription: nil)
        }
        for (i, button) in tools.enumerated() {
            if i == 3 && !motion.isHidden {
                let side: CGFloat = compact ? 24 : 38
                x -= side
                motion.frame = NSRect(x: x, y: 13, width: side, height: 30)
            }
            button.contentTintColor = secondary
            button.toolTip = labels[i].string
            button.setAccessibilityLabel(button.toolTip)
            if i >= 12 {
                button.frame = NSRect(x: i == 12 ? 12 : width-52, y: stage.midY-20, width: 40, height: 40)
                continue
            }
            button.isHidden = (i >= 7 && selected < 0) || (i == 6 && f.markup == 0)
                || (i == 1 && pending) || ((2...6).contains(i) && !canZoom)
            button.isEnabled = i != 10 || f.downloading == 0
            if button.isHidden { continue }
            if i == 4 {
                button.title = fit ? labels[14].string : String(format: "%.0f%%", 100*f.zoom)
                button.layer?.backgroundColor = secondary.withAlphaComponent(0.1).cgColor
                button.setAccessibilityValue(button.title)
            }
            if !compact && (i == 3 || i == 7) { x -= 8 }
            let side: CGFloat = i == 4 ? max(40, button.intrinsicContentSize.width+8)
                : compact ? min(32, max(21, (width-left-75)/11)) : 38
            x -= side
            button.frame = NSRect(x: x, y: 13, width: side, height: 30)
        }
        heading.update(title: title, color: historyColor(f.ink),
                       frame: NSRect(x: left, y: 18, width: max(0, x-left-8), height: 20))
        updateArrows()
        tray.isHidden = count < 2
        if count < 2 {
            for tile in tiles.values { tile.removeFromSuperview() }
            tiles.removeAll()
            return
        }
        // Leave room for the prefetch margin on either side of the page.
        let w = min(CGFloat(count)*70+16, max(1,width-24), 38*70+16)
        tray.frame = NSRect(x: (width-w)/2, y: bounds.height-88, width: w, height: 78)
        strip.frame = tray.bounds
        row.frame = NSRect(x: 0, y: 0, width: CGFloat(count)*70+16, height: 78)
        if recenter {
            let target = CGFloat(max(0, selected))*70+43-w/2
            strip.contentView.scroll(to: NSPoint(x: max(0,min(row.frame.width-w,target)), y: 0))
            strip.reflectScrolledClipView(strip.contentView)
        }
        let visible = visibleIndices
        for (i,tile) in tiles where !visible.contains(i) {
            tile.removeFromSuperview()
            tiles.removeValue(forKey: i)
        }
        if let items = f.tiles {
            for i in visible where i >= page && i < page+f.length {
                let item = items[i-page]
                if tiles[i]?.key != item.key {
                    tiles[i]?.removeFromSuperview()
                    let tile = PhotoTile(item, index: i, label: labels[item.video != 0 ? 16 : 15].string, owner: self)
                    tile.frame = NSRect(x: CGFloat(i)*70+8, y: 0, width: 70, height: 78)
                    row.addSubview(tile)
                    tiles[i] = tile
                }
                tiles[i]?.configure(selected: i == selected, tint: historyColor(f.accent))
            }
        }
        if visible.lowerBound < page || visible.upperBound > page+f.length {
            requestPage()
        }
    }

    private var visibleIndices: Range<Int> {
        let area = strip.contentView.bounds
        let first = max(0, min(count, Int(floor((area.minX-8)/70))))
        return first..<max(first, min(count,Int(ceil((area.maxX-8)/70))))
    }

    private func requestPage() {
        let first = max(0, visibleIndices.lowerBound-4)
        if requestedPage != first {
            requestedPage = first
            emit(17, UInt64(first))
        }
    }
    @objc private func scrolled() {
        guard !applying, count > 1 else { return }
        requestedPage = -1
        requestPage()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow, .inVisibleRect], owner: self)
        tracking = area
        addTrackingArea(area)
    }

    private func updateArrows(at point: NSPoint? = nil) {
        let location = point ?? window.map { convert($0.mouseLocationOutsideOfEventStream, from: nil) }
        let show = count > 1 && location.map { stage.contains($0) } == true
        tools[12].isHidden = !show
        tools[13].isHidden = !show
    }

    override func mouseMoved(with event: NSEvent) { updateArrows(at: convert(event.locationInWindow, from: nil)) }
    override func mouseEntered(with event: NSEvent) { mouseMoved(with: event) }
    override func mouseExited(with event: NSEvent) {
        tools[12].isHidden = true
        tools[13].isHidden = true
    }
    override func mouseDown(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        guard stage.contains(pt) else {
            if pt.y < 56 { window?.performDrag(with: event) }
            else { emit(0) }
            return
        }
        if let player {
            if !player.frame.contains(pt) { emit(0) }
            return
        }
        guard canZoom else { return }
        guard imageRect.contains(pt) else { emit(0); return }
        if event.clickCount == 2 {
            anchor = pt
            centerOnAnchor = true
            emit(4)
        }
        else { drag = pt }
    }
    override func mouseUp(with event: NSEvent) { drag = nil }
    override func mouseDragged(with event: NSEvent) {
        guard let start = drag else { return }
        let point = convert(event.locationInWindow, from: nil)
        pan.x += point.x - start.x
        pan.y += point.y - start.y
        drag = point
        clampPan()
        positionPicture()
    }
    override func scrollWheel(with event: NSEvent) {
        scroll(at: convert(event.locationInWindow, from: nil),
               x: event.scrollingDeltaX, y: event.scrollingDeltaY,
               notches: event.deltaY, precise: event.hasPreciseScrollingDeltas, modifiers: event.modifierFlags)
    }

    func scroll(at point: NSPoint, x: CGFloat, y: CGFloat, notches: CGFloat,
                precise: Bool, modifiers: NSEvent.ModifierFlags) {
        guard canZoom, stage.contains(point) else { return }
        if !precise {
            if notches != 0 { zoom(at: point, by: pow(1.25, notches)) }
        } else if modifiers.intersection([.control, .command]).isEmpty {
            pan.x += x
            pan.y += y
            clampPan()
            positionPicture()
        } else if y != 0 {
            zoom(at: point, by: exp(max(-1, min(1, y*0.08))))
        }
    }
    override func magnify(with event: NSEvent) {
        zoom(at: convert(event.locationInWindow, from: nil), by: max(0.1, 1+event.magnification))
    }

    func zoom(at point: NSPoint, by factor: CGFloat) {
        guard canZoom, stage.contains(point) else { return }
        anchor = point
        centerOnAnchor = false
        emit(15, 0, factor)
    }
    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 53: emit(0)
        case 123, 124:
            guard event.modifierFlags.intersection([.command, .control, .option, .shift]).isEmpty else { return }
            // Video seeks while it owns playback. Otherwise browse the album.
            if player != nil { emit(event.keyCode == 123 ? 25 : 26) }
            else { emit(event.keyCode == 123 ? 12 : 13) }
        case 48:
            var controls: [NSControl] = (tools + [motion, action]).filter { !$0.isHidden && $0.isEnabled }
            controls += player?.controls ?? []
            controls += tiles.sorted { $0.key < $1.key }.map(\.value)
            guard !controls.isEmpty else { return }
            let offset = event.modifierFlags.contains(.shift) ? -1 : 1
            let index = controls.firstIndex { $0 === window?.firstResponder } ?? (offset == 1 ? -1 : 0)
            window?.makeFirstResponder(controls[(index+offset+controls.count) % controls.count])
        case 36, 49:
            if let button = window?.firstResponder as? NSButton { button.performClick(nil) }
            else if player != nil { emit(20) }
        default:
            if player != nil, event.modifierFlags.intersection([.command, .control, .option, .shift]).isEmpty {
                switch event.charactersIgnoringModifiers?.lowercased() {
                case "m": emit(21)
                case "s": emit(22)
                default: break
                }
                return
            }
            guard canZoom else { return }
            switch event.charactersIgnoringModifiers {
            case "+","=": emit(3)
            case "-": emit(5)
            case "0": emit(18)
            default: break
            }
        }
    }
    @objc func copy(_ sender: Any?) { if canZoom { emit(2) } }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if canZoom && !event.modifierFlags.intersection([.command, .control]).isEmpty {
            switch event.charactersIgnoringModifiers {
            case "c": emit(2)
            case "+","=": emit(3)
            case "-": emit(5)
            case "0": emit(18)
            default: return super.performKeyEquivalent(with: event)
            }
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}
