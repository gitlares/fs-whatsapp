import AppKit
import AVFoundation
import ImageIO

private var viewerAssociation: UInt8 = 0

@_cdecl("fs_photo_viewer")
public func showNativePhoto(_ raw: UnsafeMutableRawPointer, _ frame: UnsafePointer<FSPhotoFrame>?,
                            _ notify: @escaping FSPhotoNotify) {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let previous = objc_getAssociatedObject(host, &viewerAssociation) as? PhotoViewer
    guard let frame, let window = host.window else {
        if let previous {
            let responder = host.window?.firstResponder as? NSView
            if responder === previous || responder?.isDescendant(of: previous) == true { host.window?.makeFirstResponder(host) }
            previous.removeFromSuperview()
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
}

// One job per visible picture. Cancellation also suppresses delivery after a
// thumbnail has left the viewport or another photo has replaced the first.
private final class PhotoRequest {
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

private class PhotoButton: NSButton {
    override var acceptsFirstResponder: Bool { true }
    override func keyDown(with event: NSEvent) {
        if let owner = target as? PhotoViewer { owner.keyDown(with: event) }
        else { super.keyDown(with: event) }
    }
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
            let generator = AVAssetImageGenerator(asset: AVURLAsset(url: URL(fileURLWithPath: path)))
            generator.maximumSize = CGSize(width: 160, height: 160)
            generator.appliesPreferredTrackTransform = true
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

final class PhotoViewer: NSView {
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
    private var drag: NSPoint?
    private var tracking: NSTrackingArea?
    private let heading = NSTextField(labelWithString: "")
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
        heading.font = .systemFont(ofSize: 14, weight: .semibold)
        heading.lineBreakMode = .byTruncatingTail
        heading.maximumNumberOfLines = 1
        addSubview(heading)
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

    private func emit(_ kind: Int, _ key: UInt64 = 0, _ factor: Double = 0) {
        send?(token, Int32(kind), key, factor)
    }
    @objc private func pressed(_ button: NSButton) { emit(button.tag) }
    @objc fileprivate func pick(_ tile: PhotoTile) { emit(14, tile.key) }

    private func load(_ limit: Int) {
        guard limit > loaded else { return }
        loaded = limit
        request = PhotoRequest(path: path, limit: limit) { [weak self] cg, original in
            guard let self else { return }
            guard let cg else { self.emit(19); return }
            self.source = original
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            self.picture.contents = cg
            CATransaction.commit()
            self.updateScale()
            self.positionPicture()
        }
    }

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
            pan.x += (center.x-old.midX)*(1-factor)
            pan.y += (center.y-old.midY)*(1-factor)
            scale = zoom
        }
        if zoom != nil { anchor = nil }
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
            token = f.token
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
        updateScale(zoom: CGFloat(f.zoom))
        if changed || previous != imageRect || oldStage != stage || oldBackground != background {
            positionPicture()
        }
        guard let labels = f.labels else { return }
        heading.stringValue = f.title.string
        heading.textColor = historyColor(f.ink)
        setAccessibilityLabel(heading.stringValue)
        let left = 14 + CGFloat(f.lights)
        var x = width-14
        let secondary = historyColor(f.secondary)
        let compact = width-left < 565
        for (i, button) in tools.enumerated() {
            button.contentTintColor = secondary
            button.toolTip = labels[i].string
            button.setAccessibilityLabel(button.toolTip)
            if i >= 12 {
                button.frame = NSRect(x: i == 12 ? 12 : width-52, y: stage.midY-20, width: 40, height: 40)
                continue
            }
            button.isHidden = (i >= 7 && selected < 0) || (i == 6 && f.markup == 0)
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
        heading.frame = NSRect(x: left, y: 18, width: max(0, x-left-8), height: 20)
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

    private func updateArrows() {
        guard let window else { return }
        let show = count > 1 && stage.contains(convert(window.mouseLocationOutsideOfEventStream, from: nil))
        tools[12].isHidden = !show
        tools[13].isHidden = !show
    }

    override func mouseMoved(with event: NSEvent) { updateArrows() }
    override func mouseEntered(with event: NSEvent) { updateArrows() }
    override func mouseExited(with event: NSEvent) { updateArrows() }
    override func mouseDown(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        guard stage.contains(pt) else {
            if pt.y < 56 { window?.performDrag(with: event) }
            else { emit(0) }
            return
        }
        guard imageRect.contains(pt) else { emit(0); return }
        if event.clickCount == 2 { anchor = pt; emit(4) }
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
        let point = convert(event.locationInWindow, from: nil)
        guard stage.contains(point) else { return }
        if event.hasPreciseScrollingDeltas && event.modifierFlags.intersection([.control,.command]).isEmpty {
            pan.x += event.scrollingDeltaX
            pan.y += event.scrollingDeltaY
            clampPan()
            positionPicture()
        } else if event.scrollingDeltaY != 0 {
            anchor = point
            emit(15, 0, exp(max(-1.0,min(1.0,Double(event.scrollingDeltaY)*0.08))))
        }
    }
    override func magnify(with event: NSEvent) {
        anchor = convert(event.locationInWindow, from: nil)
        emit(15, 0, max(0.1, 1+event.magnification))
    }
    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 53: emit(0)
        case 123: emit(12)
        case 124: emit(13)
        case 48:
            let controls = tools.filter { !$0.isHidden } + tiles.sorted { $0.key < $1.key }.map(\.value)
            guard !controls.isEmpty else { return }
            let offset = event.modifierFlags.contains(.shift) ? -1 : 1
            let index = controls.firstIndex { $0 === window?.firstResponder } ?? (offset == 1 ? -1 : 0)
            window?.makeFirstResponder(controls[(index+offset+controls.count) % controls.count])
        case 36, 49:
            if let button = window?.firstResponder as? NSButton { button.performClick(nil) }
        default:
            switch event.charactersIgnoringModifiers {
            case "+","=": emit(3)
            case "-": emit(5)
            case "0": emit(18)
            default: break
            }
        }
    }
    @objc func copy(_ sender: Any?) { emit(2) }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.modifierFlags.contains(.command) {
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
