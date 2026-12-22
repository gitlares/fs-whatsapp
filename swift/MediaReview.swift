import AppKit

// The host remains the target outside the staged files and the thumbnail row.
// The cropper and sticker card instead cover all of it.
private var reviewAssociation: UInt8 = 0

@_cdecl("fs_media_review")
public func mediaReview(_ raw: UnsafeMutableRawPointer, _ frame: UnsafePointer<FSReview>?,
                        _ notify: @escaping FSReviewEvent) {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    var old = objc_getAssociatedObject(host, &reviewAssociation) as? ReviewSurface
    if let current = old, current.token != frame?.pointee.token {
        if let focus = host.window?.firstResponder as? NSView,
           focus === current || focus.isDescendant(of: current) {
            host.window?.makeFirstResponder(host)
        }
        current.leave()
        objc_setAssociatedObject(host, &reviewAssociation, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        old = nil
    }
    guard let f = frame?.pointee, f.count > 0, let window = host.window else { return }
    let panel = old ?? ReviewSurface(f.token, f.mode, notify)
    if old == nil {
        objc_setAssociatedObject(host, &reviewAssociation, panel, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        host.addSubview(panel, positioned: .above, relativeTo: nil)
        if f.mode == 2 { host.addSubview(panel.veil, positioned: .below, relativeTo: panel) }
    }
    if panel.frame != host.bounds { panel.frame = host.bounds }
    panel.apply(f)
    if old == nil && f.mode != 0 { window.makeFirstResponder(panel) }
    if old == nil && f.mode == 2 { panel.enter(from: PreviewOrigin.take(in: window)) }
}

private final class ReviewButton: NSButton {
    var itemID: UInt64 = 0
    override var acceptsFirstResponder: Bool { true }
    weak var owner: ReviewSurface?
    override func keyDown(with event: NSEvent) {
        if let owner, [36, 49, 48, 53].contains(event.keyCode) {
            owner.keyDown(with: event)
        } else {
            super.keyDown(with: event)
        }
    }
}

private final class ReviewSurface: NSView {
    let token: UInt64
    let mode: UInt8
    private let emit: FSReviewEvent
    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    private var stage = NSRect.zero, strip = NSRect.zero, picture = NSRect.zero
    private var crop = NSRect.zero
    private var ratio: CGFloat = 1
    private var drag: (Int32, NSPoint)?
    private var selected: UInt64 = 0
    private var turns: UInt8 = 0
    private var accent = NSColor.controlAccentColor, ink = NSColor.labelColor
    private var background = NSColor.windowBackgroundColor, dim = NSColor.secondaryLabelColor
    private var image: NSImage?
    private var request: PhotoRequest?
    private var tileRequests: [PhotoRequest] = []
    private var labels: [String] = []
    private var controls: [ReviewButton] = []
    private var plates: [NSView] = []
    private var lastSize = NSSize.zero
    private var sound: UInt8 = 0
    private var favorite: UInt8 = 0
    private var loaded = false
    private let scroll = NSScrollView()
    private let row = NSView()
    private var filename: NSTextField?
    private var lastStage = NSRect.zero, lastStrip = NSRect.zero
    private var tileReady: Set<UInt64> = []
    private var stickerLines: [String] = []
    private var card = NSRect.zero
    // The sticker's card moves over a dimmed window that stays put.
    let veil = NSView()
    private var clicked: PreviewOrigin.Place?
    private var leaving = false

    init(_ token: UInt64, _ mode: UInt8, _ emit: @escaping FSReviewEvent) {
        self.token = token
        self.mode = mode
        self.emit = emit
        super.init(frame: .zero)
        if mode == 2 {
            wantsLayer = true
            veil.wantsLayer = true
        }
        if mode == 0 {
            scroll.drawsBackground = false
            scroll.hasHorizontalScroller = true
            scroll.scrollerStyle = .overlay
            scroll.documentView = row
            addSubview(scroll)
        }
    }
    required init?(coder: NSCoder) { fatalError() }

    fileprivate func enter(from place: PreviewOrigin.Place?) {
        clicked = place
        PreviewMotion.fade(veil.layer, from: 0, to: 1)
        PreviewMotion.grow(layer, frame, from: spot)
    }

    /// The whole surface scales with its card, so aim the card at the sticker.
    private var spot: NSRect? {
        guard let host = superview, picture.width > 0, let place = clicked?.current else { return nil }
        let to = host.convert(place, from: nil), from = convert(picture, to: host)
        let scale = max(0.08, min(1, to.width/from.width))
        return NSRect(x: to.midX-(from.midX-frame.minX)*scale, y: to.midY-(from.midY-frame.minY)*scale,
                      width: frame.width*scale, height: frame.height*scale)
    }

    fileprivate func leave() {
        guard mode == 2, window?.isVisible == true else {
            veil.removeFromSuperview()
            removeFromSuperview()
            return
        }
        leaving = true
        setAccessibilityHidden(true)
        CATransaction.begin()
        CATransaction.setCompletionBlock {
            self.veil.removeFromSuperview()
            self.removeFromSuperview()
        }
        PreviewMotion.fade(veil.layer, from: veil.layer?.presentation()?.opacity ?? 1, to: 0, 0.2)
        PreviewMotion.shrink(layer, frame, to: spot)
        CATransaction.commit()
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        if leaving { return nil }
        let p = convert(point, from: superview)
        if mode == 0 && !stage.contains(p) && !strip.contains(p) { return nil }
        return super.hitTest(point)
    }

    @discardableResult
    private func button(_ code: Int, _ title: String, _ icon: String?, _ frame: NSRect,
                        item: UInt64? = nil, in parent: NSView? = nil) -> ReviewButton {
        let b = ReviewButton(frame: frame)
        b.tag = code
        b.itemID = item ?? selected
        b.owner = self
        b.target = self
        b.action = #selector(click(_:))
        b.title = icon == nil ? title : ""
        b.toolTip = title
        b.setAccessibilityLabel(title)
        b.bezelStyle = .rounded
        if let icon {
            b.image = NSImage(systemSymbolName: icon, accessibilityDescription: title)
            b.imagePosition = .imageOnly
            b.imageScaling = .scaleProportionallyUpOrDown
            b.contentTintColor = dim
            b.isBordered = code != 0
            if code == 3 || code == 11 {
                b.bezelColor = accent
                b.contentTintColor = .white
            }
        }
        if #available(macOS 26.0, *), (4...7).contains(code) {
            let glass = NSGlassEffectView(frame: frame)
            glass.cornerRadius = frame.width / 2
            b.isBordered = false
            b.frame = glass.bounds.insetBy(dx: 7, dy: 7)
            let holder = NSView(frame: glass.bounds)
            holder.addSubview(b)
            glass.contentView = holder
            addSubview(glass)
            plates.append(glass)
        } else {
            (parent ?? self).addSubview(b)
        }
        controls.append(b)
        return b
    }

    @objc private func click(_ sender: ReviewButton) {
        emit(token, Int32(sender.tag), sender.itemID, 0, 0)
    }

    private func bitmap(_ item: FSReviewItem) -> NSImage? {
        let w = item.width, h = item.height
        guard let ptr = item.pixels, w > 0, h > 0, w <= 1024, h <= 1024,
              let provider = CGDataProvider(data: Data(bytes: ptr, count: 4*w*h) as CFData),
              let cg = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32,
                bytesPerRow: 4*w, space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGBitmapInfo(rawValue: (item.straight != 0 ? CGImageAlphaInfo.last :
                    CGImageAlphaInfo.premultipliedLast).rawValue),
                provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        return NSImage(cgImage: cg, size: .zero)
    }

    func apply(_ f: FSReview) {
        guard let base = f.items, let strings = f.labels else { return }
        let items = UnsafeBufferPointer(start: base, count: f.count)
        let i = items.firstIndex { $0.id == f.selected } ?? 0
        let item = items[i]
        func rect(_ a: (Float,Float,Float,Float)) -> NSRect {
            NSRect(x: CGFloat(a.0*f.scale), y: CGFloat(a.1*f.scale),
                   width: CGFloat(a.2*f.scale), height: CGFloat(a.3*f.scale))
        }
        let names = (0..<18).map { strings[$0].string }
        let changed = selected != item.id
        let tint = historyColor(f.accent)
        stage = rect(f.stage)
        strip = rect(f.strip)
        let rebuild = lastSize != bounds.size || stage != lastStage || strip != lastStrip ||
            labels != names || (mode != 2 && changed) || sound != f.sound ||
            favorite != f.favorite || tint != accent || ink != historyColor(f.ink)
        labels = names
        lastSize = bounds.size
        lastStage = stage
        lastStrip = strip
        sound = f.sound
        favorite = f.favorite
        accent = tint
        ink = historyColor(f.ink)
        dim = historyColor(f.dim)
        background = historyColor(f.background)
        veil.frame = frame
        veil.layer?.backgroundColor = historyColor(f.shadow).cgColor
        selected = item.id
        if changed || !loaded {
            if changed {
                request = nil
                image = nil
                loaded = false
            }
            if item.kind == 1 && request == nil {
                let id = item.id
                request = PhotoRequest(path: item.path.string, limit: 1920) { [weak self] cg, _ in
                    guard let self, self.selected == id else { return }
                    self.image = cg.map { NSImage(cgImage: $0, size: .zero) }
                    self.needsDisplay = true
                }
                loaded = true
            } else if item.kind == 2 {
                image = bitmap(item)
                loaded = image != nil
            }
            needsDisplay = true
        }
        if mode == 1 {
            turns = f.turns
            let room = bounds.insetBy(dx: 28, dy: 72)
            ratio = max(0.001, min(room.width / CGFloat(max(1,f.width)), room.height / CGFloat(max(1,f.height))))
            let w = CGFloat(f.width)*ratio, h = CGFloat(f.height)*ratio
            picture = NSRect(x: room.midX-w/2, y: room.midY-h/2, width: w, height: h)
            crop = NSRect(x: picture.minX+CGFloat(f.crop.0)*ratio, y: picture.minY+CGFloat(f.crop.1)*ratio,
                          width: CGFloat(f.crop.2)*ratio, height: CGFloat(f.crop.3)*ratio)
            needsDisplay = true
        }
        let newTiles = mode == 0 && items.contains { $0.pixels != nil && !tileReady.contains($0.id) }
        guard rebuild || newTiles else { return }
        let focus = window?.firstResponder as? ReviewButton
        controls.forEach { $0.removeFromSuperview() }
        controls.removeAll()
        plates.forEach { $0.removeFromSuperview() }
        plates.removeAll()
        tileRequests.removeAll()
        tileReady.removeAll()
        filename?.removeFromSuperview()
        filename = nil
        if mode == 0 {
            review(items, item)
        } else if mode == 1 {
            let x = bounds.maxX-68, y = bounds.maxY-66
            button(11, labels[8], "checkmark", NSRect(x:x-48,y:32,width:36,height:36))
            button(10, labels[7], "xmark", NSRect(x:x,y:32,width:36,height:36))
            button(14, labels[11], nil, NSRect(x:x-56,y:y,width:96,height:36))
            button(13, labels[10], "rotate.right", NSRect(x:x-104,y:y,width:36,height:36))
            button(12, labels[9], "rotate.left", NSRect(x:x-152,y:y,width:36,height:36))
        } else {
            sticker()
        }
        if let focus, let next = controls.first(where: { $0.tag == focus.tag && $0.itemID == focus.itemID }) {
            window?.makeFirstResponder(next)
        }
        needsDisplay = true
    }

    private func review(_ items: UnsafeBufferPointer<FSReviewItem>, _ item: FSReviewItem) {
        picture = NSRect(x: stage.minX+20, y: stage.minY+62,
                         width: max(0,stage.width-40), height: max(0,stage.height-82))
        var x = stage.maxX-44
        for (code, label, symbol) in [(4,3,"xmark"), (5,4,"eye"), (6,5,"pencil"), (7,6,"crop")] {
            if code == 5 && item.kind == 2 || code >= 6 && item.kind == 0 { continue }
            button(code, labels[label], symbol, NSRect(x:x,y:stage.minY+6,width:36,height:36))
            x -= 46
        }
        if item.kind == 0 {
            let url = URL(fileURLWithPath: item.path.string)
            let name = NSTextField(wrappingLabelWithString: url.lastPathComponent)
            name.alignment = .center
            name.textColor = ink
            name.frame = NSRect(x:picture.minX,y:picture.midY,width:picture.width,height:56)
            addSubview(name)
            filename = name
            Task { @MainActor [weak name] in
                let size = await Task.detached(priority: .utility) {
                    try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize
                }.value
                guard let size else { return }
                let bytes = ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file)
                name?.stringValue = url.lastPathComponent + "\n" + bytes
            }
        }
        scroll.frame = NSRect(x:strip.minX+8,y:strip.minY+2,width:max(0,strip.width-76),height:56)
        row.frame = NSRect(x:0,y:0,width:max(scroll.bounds.width, CGFloat(items.count+1)*64),height:56)
        for (i,tile) in items.enumerated() {
            let path = tile.path.string
            let label = labels[tile.kind == 2 ? 12 : 13].replacingOccurrences(of:"{}",with:String(i+1))
            let title = path.isEmpty ? label : label + ": " + URL(fileURLWithPath:path).lastPathComponent
            let x = CGFloat(i)*64
            let b = button(0,title,"doc",NSRect(x:x,y:0,width:56,height:56),item:tile.id,in:row)
            b.wantsLayer = true
            b.layer?.cornerRadius = 12
            b.layer?.masksToBounds = true
            b.layer?.backgroundColor = NSColor.quaternaryLabelColor.cgColor
            if tile.id == selected {
                b.layer?.borderColor = accent.cgColor
                b.layer?.borderWidth = 2
                b.setAccessibilityValue(true)
            }
            if tile.kind == 1 {
                tileRequests.append(PhotoRequest(path:path,limit:112) { [weak b] cg, _ in
                    if let cg { b?.image = NSImage(cgImage:cg,size:.zero) }
                })
            } else if tile.pixels != nil {
                tileReady.insert(tile.id)
                if let source = tile.id == selected ? image : bitmap(tile) {
                    let thumbnail = NSImage(size: NSSize(width:48,height:48))
                    thumbnail.lockFocus()
                    source.draw(in:NSRect(x:0,y:0,width:48,height:48))
                    thumbnail.unlockFocus()
                    b.image = thumbnail
                }
            }
            button(1,labels[1],"xmark",NSRect(x:x+36,y:36,width:20,height:20),item:tile.id,in:row)
        }
        button(2,labels[0],"plus",NSRect(x:CGFloat(items.count)*64+8,y:8,width:40,height:40),in:row)
        button(3,labels[2],"paperplane.fill",NSRect(x:strip.maxX-56,y:strip.minY+8,width:44,height:44))
    }

    private func sticker() {
        stickerLines = labels[16...17].filter { !$0.isEmpty }
        while !stickerLines.isEmpty && bounds.height < 174 + CGFloat(stickerLines.count)*26 {
            stickerLines.removeLast()
        }
        let space = 110+CGFloat(stickerLines.count)*26
        let side = max(64,min(300,bounds.height-space,bounds.width-48))
        card = NSRect(x:bounds.midX-side/2-20,y:bounds.midY-(side+space)/2,width:side+40,height:side+space)
        picture = NSRect(x:card.minX+20,y:card.minY+20,width:side,height:side)
        if favorite != 0 {
            button(31,labels[14],nil,NSRect(x:card.minX+16,y:card.maxY-54,width:card.width-32,height:32))
        }
        if sound != 0 {
            let symbol = ["","speaker.slash","speaker.wave.2","hourglass","exclamationmark.circle"][Int(sound)]
            button(32,labels[15],symbol,NSRect(x:picture.minX+6,y:picture.minY+6,width:28,height:28))
        }
    }

    private var handles: [NSPoint] {
        [NSPoint(x:crop.minX,y:crop.midY), NSPoint(x:crop.maxX,y:crop.midY),
         NSPoint(x:crop.midX,y:crop.minY), NSPoint(x:crop.midX,y:crop.maxY),
         NSPoint(x:crop.minX,y:crop.minY), NSPoint(x:crop.maxX,y:crop.minY),
         NSPoint(x:crop.minX,y:crop.maxY), NSPoint(x:crop.maxX,y:crop.maxY)]
    }
    override func draw(_ dirtyRect:NSRect) {
        if mode == 2 {
            background.setFill()
            NSBezierPath(roundedRect:card,xRadius:16,yRadius:16).fill()
            for (i,line) in stickerLines.enumerated() {
                let paragraph = NSMutableParagraphStyle()
                paragraph.alignment = .center
                paragraph.lineBreakMode = .byTruncatingTail
                (line as NSString).draw(in:NSRect(x:picture.minX,y:picture.maxY+16+CGFloat(i)*26,width:picture.width,height:22),
                    withAttributes:[.font:NSFont.systemFont(ofSize:i == 0 ? 14.5 : 13,weight:i == 0 ? .medium : .regular),
                      .foregroundColor:i == 0 ? ink : dim, .paragraphStyle:paragraph])
            }
        } else if mode == 1 {
            background.setFill()
            bounds.fill()
        }
        if let image, image.size.width > 0, image.size.height > 0 {
            NSGraphicsContext.saveGraphicsState()
            let transform = NSAffineTransform()
            transform.translateX(by:picture.midX,yBy:picture.midY)
            transform.rotate(byDegrees:CGFloat(turns)*90)
            transform.concat()
            var size = picture.size
            if mode != 1 {
                let factor = min(size.width/image.size.width,size.height/image.size.height)
                size = NSSize(width:image.size.width*factor,height:image.size.height*factor)
            } else if turns%2 != 0 {
                size = NSSize(width:size.height,height:size.width)
            }
            let rect = NSRect(x:-size.width/2,y:-size.height/2,width:size.width,height:size.height)
            if mode == 0 { NSBezierPath(roundedRect:rect,xRadius:12,yRadius:12).addClip() }
            image.draw(in:rect,from:.zero,operation:.sourceOver,fraction:1,respectFlipped:true,hints:nil)
            NSGraphicsContext.restoreGraphicsState()
        } else {
            let icon = filename == nil ? "photo" : "doc"
            NSImage(systemSymbolName:icon,accessibilityDescription:nil)?.draw(
                in:NSRect(x:picture.midX-25,y:picture.midY-58,width:50,height:50),
                from:.zero,operation:.sourceOver,fraction:1,respectFlipped:true,hints:nil)
        }
        guard mode == 1 else { return }
        let veil = NSBezierPath(rect:picture)
        veil.append(NSBezierPath(rect:crop))
        veil.windingRule = .evenOdd
        background.withAlphaComponent(0.7).setFill()
        veil.fill()
        accent.setStroke()
        let line = NSBezierPath(rect:crop.insetBy(dx:1,dy:1))
        line.lineWidth = 2
        line.stroke()
        accent.setFill()
        NSColor.white.setStroke()
        for p in handles {
            let handle = NSBezierPath(roundedRect:NSRect(x:p.x-6.5,y:p.y-6.5,width:13,height:13),xRadius:2,yRadius:2)
            handle.fill()
            handle.stroke()
        }
    }

    override func mouseDown(with event:NSEvent) {
        let p = convert(event.locationInWindow,from:nil)
        if mode == 2 && (!card.contains(p) || picture.contains(p)) { emit(token,30,0,0,0) }
        guard mode == 1 else { return }
        if let i = handles.lastIndex(where: { abs($0.x-p.x)<=11 && abs($0.y-p.y)<=11 }) {
            drag = (Int32(i+21),p)
        } else if crop.contains(p) {
            drag = (20,p)
        }
    }
    override func mouseDragged(with event:NSEvent) {
        guard let (edge,start) = drag else { return }
        let p = convert(event.locationInWindow,from:nil)
        let dx = ((p.x-start.x)/ratio).rounded(), dy = ((p.y-start.y)/ratio).rounded()
        if dx == 0 && dy == 0 { return }
        drag = (edge,NSPoint(x:start.x+dx*ratio,y:start.y+dy*ratio))
        emit(token,edge,selected,dx,dy)
    }
    override func mouseUp(with event:NSEvent) { drag = nil }
    override func keyDown(with event:NSEvent) {
        switch event.keyCode {
        case 53: emit(token,mode == 2 ? 30 : mode == 1 ? 10 : 4,selected,0,0)
        case 36,49:
            if let b = window?.firstResponder as? ReviewButton { b.performClick(nil) }
            else if mode == 1 { emit(token,11,selected,0,0) }
        case 48:
            guard !controls.isEmpty else { return }
            let offset = event.modifierFlags.contains(.shift) ? -1 : 1
            let current = controls.firstIndex { $0 === window?.firstResponder } ?? (offset == 1 ? -1 : 0)
            let next = current+offset
            if mode == 0 && !controls.indices.contains(next) { window?.makeFirstResponder(superview); return }
            let b = controls[(next+controls.count)%controls.count]
            b.scrollToVisible(b.bounds)
            window?.makeFirstResponder(b)
        default:
            if mode == 0 { super.keyDown(with:event) }
        }
    }
}
