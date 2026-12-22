import AppKit
import ImageIO

private struct CallData: Decodable {
    struct Face: Decodable {
        let name, initials: String
        let path, icon: String?
        let fill: UInt32
    }
    struct Tile: Decodable {
        let rect: [CGFloat]
        let face: Face?
        let muted, invited, video: Bool
        let extra: Int
    }
    struct Menu: Decodable, Equatable {
        let title: String
        let items: [String]
        let checked: Int
    }
    struct Button: Decodable, Equatable {
        let kind: Int
        let rect: [CGFloat]
        let svg, label: String
        let size: CGFloat
        let ink: UInt32
        let tint: UInt32?
        let enabled: Bool
        let menu: Menu?
    }
    struct Picture: Decodable {
        let rect, uv: [CGFloat]
        let radius: CGFloat
    }
    let strip, ringing, video, link, remote, fullscreen: Bool
    let rect: [CGFloat]
    let colors: [UInt32]
    let peer: Face
    let status, hint, invited: String
    let statusInk: UInt32
    let notes: [String]
    let faces: [Face]
    let extra: Int
    let tiles: [Tile]
    let images: [Picture]
    let controls: [Button]
    let openMenu: Int?
}

private func callBox(_ b: [CGFloat]) -> NSRect {
    NSRect(x: b[0], y: b[1], width: b[2], height: b[3])
}

private typealias CallClick = @convention(c) (UInt64, Int32, Int32) -> Void
private typealias CallRelease = @convention(c) (UnsafeRawPointer) -> Void

// A provider owns one strong Rust reference until Core Animation releases the
// frame. No staging bitmap, copy or second cache for the local camera.
private final class CallPixels {
    let token: UnsafeRawPointer
    let release: CallRelease
    init(_ token: UnsafeRawPointer, _ release: @escaping CallRelease) {
        self.token = token
        self.release = release
    }
    deinit { release(token) }
}

private class CallLayerView: NSView {
    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
}

private final class CallPlane: CallLayerView {
    private let picture = CALayer()
    private weak var owner: CallPixels?

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.masksToBounds = true
        layer?.addSublayer(picture)
    }
    required init?(coder: NSCoder) { fatalError() }

    func position(_ spec: CallData.Picture, outline: NSColor) {
        frame = callBox(spec.rect)
        layer?.cornerRadius = spec.radius
        layer?.borderWidth = spec.radius == 12 ? 1 : 0
        layer?.borderColor = outline.cgColor
        let uv = spec.uv
        picture.bounds = bounds
        picture.position = CGPoint(x: bounds.midX, y: bounds.midY)
        picture.contentsRect = CGRect(x: min(uv[0], uv[2]), y: uv[1],
                                      width: abs(uv[2]-uv[0]), height: uv[3]-uv[1])
        picture.setAffineTransform(CGAffineTransform(scaleX: uv[0] > uv[2] ? -1 : 1, y: 1))
    }

    func display(_ pixels: CallPixels, _ data: UnsafeRawPointer, _ w: Int, _ h: Int) {
        guard owner?.token != pixels.token else { return }
        let reference = Unmanaged.passRetained(pixels)
        guard let provider = CGDataProvider(dataInfo: reference.toOpaque(), data: data, size: w*h*4,
            releaseData: { info, _, _ in
                if let info { Unmanaged<CallPixels>.fromOpaque(info).release() }
            }) else { reference.release(); return }
        guard let image = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32,
                bytesPerRow: w*4, space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent) else { return }
        owner = pixels
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.contents = image
        CATransaction.commit()
    }
}

private final class CallButton: NSButton {
    weak var surface: NativeCall?
    var item: CallData.Button?
    private var menuTicket: UInt64 = 0
    private weak var activeMenu: NSMenu?

    override var acceptsFirstResponder: Bool { isEnabled }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 36, 76: performClick(nil)
        case 53: surface?.escape()
        case 48: surface?.step(from: self, previous: event.modifierFlags.contains(.shift))
        default: super.keyDown(with: event)
        }
    }

    func cancelMenu() { activeMenu?.cancelTracking() }

    @objc func press() {
        guard let item, isEnabled, let surface else { return }
        guard let list = item.menu else {
            surface.send(item.kind, -1)
            return
        }
        let menu = NSMenu(title: list.title)
        menu.autoenablesItems = false
        let title = menu.addItem(withTitle: list.title, action: nil, keyEquivalent: "")
        title.isEnabled = false
        for (i, label) in list.items.enumerated() {
            let row = menu.addItem(withTitle: label, action: #selector(chosen(_:)), keyEquivalent: "")
            row.target = self
            row.tag = i
            row.state = i == list.checked ? .on : .off
        }
        menuTicket = surface.ticket
        activeMenu = menu
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: isFlipped ? bounds.height : 0), in: self)
        activeMenu = nil
    }

    @objc private func chosen(_ sender: NSMenuItem) {
        guard let item, isEnabled, let surface, menuTicket == surface.ticket else { return }
        surface.send(item.kind, sender.tag)
    }
}

private final class NativeCall: CallLayerView {
    static weak var active: NativeCall?
    var ticket: UInt64 = 0
    private var callback: CallClick?
    private var model: CallData?
    var planes: [CallPlane] = []
    var buttons: [Int: CallButton] = [:]
    private var holders: [Int: NSView] = [:]
    private let captions = CallCaptions()
    private weak var previousResponder: NSResponder?
    private var menuShown: Int?

    override var acceptsFirstResponder: Bool { model?.strip == false }
    override func scrollWheel(with event: NSEvent) {}
    override func mouseDown(with event: NSEvent) {}
    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 53: escape()
        case 48: step(from: nil, previous: event.modifierFlags.contains(.shift))
        default: super.keyDown(with: event)
        }
    }

    func escape() {
        guard let model, !model.strip, !model.ringing else { return }
        if model.fullscreen { buttons[9]?.performClick(nil) }
        else { buttons[8]?.performClick(nil) }
    }

    func step(from button: NSButton?, previous: Bool) {
        guard let model else { return }
        if model.strip {
            if previous { window?.selectPreviousKeyView(button) }
            else { window?.selectNextKeyView(button) }
            return
        }
        let keys = model.controls.filter(\.enabled).compactMap { buttons[$0.kind] }
        guard !keys.isEmpty else { return }
        let index = keys.firstIndex(where: { $0 === button }) ?? (previous ? 0 : -1)
        window?.makeFirstResponder(keys[(index + (previous ? -1 : 1) + keys.count) % keys.count])
    }

    func button(at local: NSPoint) -> CallButton? {
        guard let model else { return nil }
        for item in model.controls.reversed() {
            let box = callBox(item.rect)
            if model.strip ? box.contains(local) : hypot(local.x-box.midX, local.y-box.midY) <= box.width/2 {
                return buttons[item.kind]
            }
        }
        return nil
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let local = convert(point, from: superview)
        guard bounds.contains(local), !isHidden else { return nil }
        if let button = button(at: local) { return button }
        return self
    }

    func send(_ id: Int, _ sub: Int) {
        callback?(ticket, Int32(id), Int32(sub))
    }

    func detach() {
        callback = nil
        for b in buttons.values { b.cancelMenu() }
        if let responder = window?.firstResponder as? NSView, responder.isDescendant(of: self) || responder === self {
            window?.makeFirstResponder(previousResponder ?? superview)
        }
        removeFromSuperview()
        NativeCall.active = nil
    }

    func update(_ data: CallData, host: NSView, scale: CGFloat, ticket: UInt64, notify: @escaping CallClick) {
        let changedMode = model?.strip != data.strip
        let wasRinging = model?.ringing
        self.ticket = ticket
        callback = notify
        model = data
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        let box = callBox(data.rect)
        frame = NSRect(x: box.minX*scale, y: host.isFlipped ? box.minY*scale : host.bounds.height-box.maxY*scale,
                       width: box.width*scale, height: box.height*scale)
        bounds = NSRect(origin: .zero, size: box.size)
        wantsLayer = true
        layer?.backgroundColor = (data.strip ? ink(data.colors[4]) : data.remote ? .black : ink(data.colors[0])).cgColor
        captions.frame = bounds
        if captions.superview == nil { addSubview(captions) }
        captions.configure(data)
        while planes.count > data.images.count { planes.removeLast().removeFromSuperview() }
        for (i, image) in data.images.enumerated() {
            if planes.count <= i {
                let plane = CallPlane(frame: .zero)
                addSubview(plane, positioned: .below, relativeTo: captions)
                planes.append(plane)
            }
            planes[i].position(image, outline: ink(data.colors[10]))
        }

        let kept = Set(data.controls.map(\.kind))
        for id in Array(buttons.keys) where !kept.contains(id) || changedMode {
            buttons.removeValue(forKey: id)?.cancelMenu()
            holders.removeValue(forKey: id)?.removeFromSuperview()
        }
        for item in data.controls { updateButton(item, strip: data.strip) }
        if (changedMode || wasRinging != data.ringing) && !data.strip {
            if changedMode { previousResponder = window?.firstResponder }
            window?.makeFirstResponder(self)
        } else if changedMode && data.strip && window?.firstResponder === self {
            window?.makeFirstResponder(previousResponder ?? superview)
        }
        if data.openMenu != menuShown {
            menuShown = data.openMenu
            if let id = menuShown, let button = buttons[id] {
                DispatchQueue.main.async { [weak button] in button?.performClick(nil) }
            }
        }
    }

    private func updateButton(_ item: CallData.Button, strip: Bool) {
        let box = callBox(item.rect)
        let button = buttons[item.kind] ?? CallButton(frame: .zero)
        if button.superview == nil {
            button.target = button
            button.action = #selector(CallButton.press)
            button.isBordered = false
            button.surface = self
            button.imageScaling = .scaleNone
            button.focusRingType = .exterior
            let holder: NSView
            if strip {
                holder = button
            } else if #available(macOS 26, *) {
                let glass = NSGlassEffectView(frame: box)
                glass.cornerRadius = box.width/2
                glass.contentView = button
                holder = glass
            } else {
                let panel = NSVisualEffectView(frame: box)
                panel.material = .popover
                panel.blendingMode = .withinWindow
                panel.wantsLayer = true
                panel.layer?.cornerRadius = box.width/2
                panel.layer?.masksToBounds = true
                panel.addSubview(button)
                holder = panel
            }
            holders[item.kind] = holder
            buttons[item.kind] = button
            addSubview(holder)
        }
        guard let holder = holders[item.kind], button.item != item else { return }
        if button.item?.menu != item.menu { button.cancelMenu() }
        button.item = item
        holder.frame = box
        if !strip {
            if #available(macOS 26, *), let glass = holder as? NSGlassEffectView {
                glass.tintColor = item.tint.map(ink)
            } else {
                button.frame = holder.bounds
                button.wantsLayer = true
                button.layer?.backgroundColor = item.tint.map(ink)?.cgColor
            }
        }
        button.toolTip = item.label
        button.setAccessibilityLabel(item.label)
        button.isEnabled = item.enabled
        button.contentTintColor = ink(item.ink)
        if item.kind == 12 {
            button.imagePosition = .noImage
            button.attributedTitle = NSAttributedString(string: item.label, attributes: [
                .font: NSFont.systemFont(ofSize: 13, weight: .semibold), .foregroundColor: ink(item.ink)])
        } else {
            button.imagePosition = .imageOnly
            let image = NSImage(data: Data(item.svg.utf8))
            image?.isTemplate = true
            image?.size = NSSize(width: item.size, height: item.size)
            button.image = image
        }
    }
}

private final class CallCaptions: CallLayerView {
    private var model: CallData?
    private var photos: [String: NSImage] = [:]
    private let scrim = NSColor.black.withAlphaComponent(150 / 255)

    func configure(_ data: CallData) {
        wantsLayer = true
        model = data
        let faces = [data.peer] + data.faces + data.tiles.compactMap(\.face)
        let used = Set(faces.compactMap(\.path))
        photos = photos.filter { used.contains($0.key) }
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
        var text = [data.peer.name, data.status, data.hint] + data.notes
        text += data.faces.map(\.name)
        text += data.tiles.compactMap { tile in
            tile.face.map { $0.name + (tile.invited ? ", " + data.invited : "") }
        }
        setAccessibilityLabel(text.filter { !$0.isEmpty }.joined(separator: ", "))
        needsDisplay = true
    }

    private func line(_ s: String, _ at: NSRect, _ size: CGFloat, _ weight: NSFont.Weight,
                      _ color: NSColor, left: Bool = false) {
        guard !s.isEmpty, at.width > 0 else { return }
        let p = NSMutableParagraphStyle()
        p.alignment = left ? .left : .center
        p.lineBreakMode = .byTruncatingTail
        let f = NSFont.systemFont(ofSize: size, weight: weight)
        let height = ceil(f.ascender - f.descender + f.leading)
        let box = NSRect(x: at.minX, y: at.midY - height/2, width: at.width, height: height)
        (s as NSString).draw(in: box, withAttributes: [.font: f, .paragraphStyle: p, .foregroundColor: color])
    }

    private func fill(_ rect: NSRect, _ radius: CGFloat, _ color: NSColor) {
        color.setFill()
        NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius).fill()
    }

    private func symbol(_ name: String, _ at: NSRect, _ ink: NSColor) {
        guard let image = NSImage(systemSymbolName: name, accessibilityDescription: nil) else { return }
        let shape = NSImage(size: at.size, flipped: true) { area in
            image.draw(in: area)
            ink.setFill()
            area.fill(using: .sourceAtop)
            return true
        }
        shape.draw(in: at)
    }

    private func avatar(_ face: CallData.Face, _ box: NSRect, link: Bool = false) {
        let r = box.width/2
        if link, let model {
            fill(box, r, ink(model.colors[9]))
            symbol("link", box.insetBy(dx: r*0.55, dy: r*0.55), ink(model.colors[1]))
            return
        }
        if let path = face.path {
            if photos[path] == nil,
               let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
               let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                    kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceCreateThumbnailWithTransform: true,
                    kCGImageSourceThumbnailMaxPixelSize: max(1, Int(convertToBacking(box).width.rounded(.up)))
               ] as CFDictionary) {
                photos[path] = NSImage(cgImage: cg, size: box.size)
            }
            if let photo = photos[path] {
                NSGraphicsContext.saveGraphicsState()
                NSBezierPath(ovalIn: box).addClip()
                photo.draw(in: box, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
                NSGraphicsContext.restoreGraphicsState()
                return
            }
        }
        fill(box, r, ink(face.fill))
        if let svg = face.icon, let icon = NSImage(data: Data(svg.utf8)) {
            icon.draw(in: box.insetBy(dx: r/2, dy: r/2), from: .zero, operation: .sourceOver,
                      fraction: 1, respectFlipped: true, hints: nil)
        } else { line(face.initials, box, box.width*0.38, .semibold, .white) }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let data = model else { return }
        let c = data.colors.map(ink)
        let w = bounds.width, h = bounds.height
        func row(_ y: CGFloat, _ height: CGFloat, inset: CGFloat = 24) -> NSRect {
            NSRect(x: inset, y: y, width: max(0,w-2*inset), height: height)
        }
        if data.strip {
            symbol(data.video ? "video" : "phone", NSRect(x: 14, y: h/2-8, width: 16, height: 16), c[5])
            line(data.peer.name + "   " + data.status,
                 NSRect(x: 40, y: 0, width: w - (data.controls.isEmpty ? 54 : 270), height: h),
                 13, .semibold, c[5], left: true)
            return
        }
        let statusColor = ink(data.statusInk)
        var below: CGFloat
        if !data.tiles.isEmpty {
            line(data.peer.name, row(24,24,inset:80), 19, .bold, c[1])
            line(data.status, row(50,19,inset:80), 13.5, .medium, statusColor)
            for tile in data.tiles { drawTile(tile, data, c) }
            below = h-100-CGFloat(data.notes.count)*22
        } else if data.remote {
            let title = (data.peer.name as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: 15, weight: .semibold)]).width
            let detail = (data.status as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: 13, weight: .medium)]).width
            let inset = max(72, (w-max(title,detail)-28)/2)
            fill(row(28,48,inset:inset),14,scrim)
            line(data.peer.name,row(34,19,inset:inset+14),15,.semibold,.white)
            line(data.status,row(53,17,inset:inset+14),13,.medium,.white)
            below = 82
        } else {
            let inner = h-48
            let size = min(data.ringing ? 160 : 168, max(96,inner*(data.ringing ? 0.24 : 0.26)))
            let top = max(12, min(24+inner*(data.ringing ? 0.18 : 0.16),h-size-(data.ringing ? 265 : 200)))
            avatar(data.peer, NSRect(x:(w-size)/2,y:top,width:size,height:size),link:data.link)
            let base = top+size+18
            line(data.peer.name,row(base,32),26,.bold,c[1])
            line(data.status,row(base+38,20),15,.medium,statusColor)
            below = base+62
            if !data.hint.isEmpty {
                line(data.hint,row(below,19),12.5,.medium,c[4])
                below += 22
            }
            if data.ringing {
                let n = data.faces.count + (data.extra > 0 ? 1 : 0)
                for i in 0..<n {
                    let x = (w-36)/2 + (CGFloat(i)-CGFloat(n-1)/2)*25.92
                    let box = NSRect(x:x,y:below+12,width:36,height:36)
                    fill(box.insetBy(dx:-2,dy:-2),20,c[0])
                    if i < data.faces.count { avatar(data.faces[i],box) }
                    else {
                        fill(box,18,c[9])
                        line("+\(data.extra)",box,13,.semibold,c[1])
                    }
                }
                for b in data.controls {
                    let rect = callBox(b.rect)
                    line(b.label, NSRect(x:rect.midX-60,y:rect.maxY+6,width:120,height:20),13,.medium,c[2])
                }
                return
            }
        }
        for note in data.notes {
            if data.remote { fill(row(below,21,inset:74),8,scrim) }
            line(note,row(below,20,inset:80),12.5,.medium,c[7])
            below += 22
        }
    }

    private func drawTile(_ tile: CallData.Tile, _ data: CallData, _ c: [NSColor]) {
        let r = callBox(tile.rect)
        if !tile.video { fill(r,14,c[8]) }
        guard let face = tile.face else {
            line("+\(tile.extra)",r,24,.bold,c[2])
            return
        }
        if tile.video {
            let size = (face.name as NSString).size(withAttributes: [.font:NSFont.systemFont(ofSize:13,weight:.semibold)])
            let plate = NSRect(x:r.minX+10,y:r.maxY-34,width:min(r.width-20,size.width+16),height:24)
            fill(plate,8,scrim)
            line(face.name,plate.insetBy(dx:8,dy:0),13,.semibold,.white)
        } else {
            let label: CGFloat = tile.invited ? 40 : 22
            let size = min(120,max(28,min(r.width/2,r.height-label-24)))
            let box = NSRect(x:r.midX-size/2,y:r.midY-(size+8+label)/2,width:size,height:size)
            avatar(face,box)
            if tile.invited { fill(box,size/2,c[8].withAlphaComponent(0.55)) }
            let name = NSRect(x:r.minX+8,y:box.maxY+8,width:r.width-16,height:20)
            line(face.name,name,14,.semibold,tile.invited ? c[2] : c[1])
            if tile.invited { line(data.invited,name.offsetBy(dx:0,dy:20),12,.medium,c[3]) }
        }
        if tile.muted {
            let badge = NSRect(x:r.maxX-40,y:r.minY+10,width:30,height:30)
            fill(badge,15,c[6])
            symbol("mic.slash",badge.insetBy(dx:7,dy:7),.white)
        }
    }
}

@_cdecl("fs_call_show")
func fsCallShow(_ pointer: UnsafeMutableRawPointer, _ bytes: UnsafePointer<UInt8>, _ count: Int,
                _ ppp: Double, _ ticket: UInt64,
                _ notify: @escaping @convention(c) (UInt64, Int32, Int32) -> Void) -> Bool {
    let host = Unmanaged<NSView>.fromOpaque(pointer).takeUnretainedValue()
    guard let window = host.window,
          let data = try? JSONDecoder().decode(CallData.self, from:Data(bytes:bytes,count:count)) else {
        fsCallClose()
        return false
    }
    if NativeCall.active?.superview !== host { fsCallClose() }
    let view = NativeCall.active ?? NativeCall(frame:.zero)
    if view.superview == nil {
        host.addSubview(view,positioned:.above,relativeTo:nil)
        NativeCall.active = view
    }
    view.update(data,host:host,scale:ppp/window.backingScaleFactor,ticket:ticket,notify:notify)
    return true
}

@_cdecl("fs_call_close")
func fsCallClose() { NativeCall.active?.detach() }

@_cdecl("fs_call_video")
func fsCallVideo(_ index: Int, _ owner: UnsafeRawPointer, _ bytes: UnsafeRawPointer, _ w: Int, _ h: Int,
                 _ release: @escaping @convention(c) (UnsafeRawPointer) -> Void) {
    let pixels = CallPixels(owner,release)
    guard let view = NativeCall.active, view.planes.indices.contains(index) else { return }
    view.planes[index].display(pixels,bytes,w,h)
}

@_cdecl("fs_call_hit")
func fsCallHit(_ x: Double, _ y: Double) -> Int32 {
    guard let view = NativeCall.active else { return -1 }
    let point = view.convert(NSPoint(x:x,y:y),from:view.superview)
    return Int32(view.button(at:point)?.item?.kind ?? -1)
}

@_cdecl("fs_call_press")
func fsCallPress(_ id: Int32, _ sub: Int32) -> Bool {
    guard let view = NativeCall.active, let button = view.buttons[Int(id)], button.isEnabled,
          let item = button.item else { return false }
    if let menu = item.menu {
        guard menu.items.indices.contains(Int(sub)) else { return false }
        view.send(item.kind, Int(sub))
    } else {
        guard sub == -1 else { return false }
        button.performClick(nil)
    }
    return true
}

@_cdecl("fs_call_frames")
func fsCallFrames(_ output: UnsafeMutablePointer<Double>, _ limit: Int) -> Int {
    guard let view = NativeCall.active else { return 0 }
    var n = 0
    for button in view.buttons.values.prefix(limit) {
        let rect = button.convert(button.bounds,to:view.superview)
        output[n*3] = rect.minX
        output[n*3+1] = rect.minY
        output[n*3+2] = rect.width
        n += 1
    }
    return n
}

@_cdecl("fs_call_snapshot")
func fsCallSnapshot(_ target: UnsafeMutableRawPointer,
                    _ copy: @convention(c) (UnsafeMutableRawPointer,UnsafePointer<UInt8>,Int,Int64,Int64) -> Void) {
    guard let view = NativeCall.active, let host = view.superview, let window = view.window,
          let rep = view.bitmapImageRepForCachingDisplay(in:view.bounds) else { return }
    view.cacheDisplay(in:view.bounds,to:rep)
    let top = host.isFlipped ? view.frame.minY : host.bounds.height-view.frame.maxY
    guard let png = rep.representation(using:.png,properties:[:]) else { return }
    png.withUnsafeBytes { bytes in
        guard let raw = bytes.bindMemory(to:UInt8.self).baseAddress else { return }
        copy(target,raw,png.count,Int64(view.frame.minX*window.backingScaleFactor),Int64(top*window.backingScaleFactor))
    }
}
