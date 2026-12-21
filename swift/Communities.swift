import AppKit
import ImageIO

private typealias CommunityData = [String: Any]

private func string(_ row: CommunityData, _ key: String) -> String {
    row[key] as? String ?? ""
}

private func communityPicture(_ row: CommunityData, size: CGFloat) -> NSImage? {
    let path = string(row, "avatar")
    if !path.isEmpty, let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
       let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceThumbnailMaxPixelSize: Int(size * 2),
        kCGImageSourceCreateThumbnailWithTransform: true
       ] as CFDictionary) {
        return NSImage(cgImage: image, size: NSSize(width: size, height: size))
    }
    return NSImage(systemSymbolName: row["bell"] as? Bool == true ? "bell" : "person.2", accessibilityDescription: nil)
}

private class FlippedCommunity: NSView {
    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
}

private func descriptionHeight(_ row: CommunityData, width: CGFloat) -> CGFloat {
    let text = string(row, "description")
    if text.isEmpty { return 0 }
    let label = NSTextField(wrappingLabelWithString: text)
    label.font = .systemFont(ofSize: 13)
    return ceil(label.sizeThatFits(NSSize(width: max(1, width), height: .greatestFiniteMagnitude)).height) + 12
}

@_cdecl("fs_community_height")
func fsCommunityHeight(_ ptr: UnsafePointer<UInt8>, _ count: Int, _ width: Float) -> Float {
    guard let page = try? JSONSerialization.jsonObject(with: Data(bytes: ptr, count: count)) as? CommunityData else { return 0 }
    let rows = page["rows"] as? [CommunityData] ?? []
    let buttons = page["buttons"] as? [CommunityData] ?? []
    let height = 60 + 10 + 34 + rows.count * 36 + (buttons.isEmpty ? 0 : 40) + (rows.isEmpty ? 0 : 28)
    return Float(CGFloat(height) + descriptionHeight(page, width: CGFloat(width) - 20))
}

private final class CommunityView: FlippedCommunity {
    var kind: Int32 = 0
    var pending: Int32 = 0
    var wake: (@convention(c) () -> Void)?
    var data = Data()
    let canvas = FlippedCommunity()
    var scroll: NSScrollView?
    var oldScale: CGFloat = 0
    var subject = ""
    @objc func activate(_ sender: NSButton) {
        guard pending == 0 else { return }
        pending = Int32(sender.tag)
        wake?()
    }
    @objc func choose(_ sender: NSMenuItem) { pending = Int32(sender.tag) }

    func menu(_ page: CommunityData, anchor: NSPoint, host: NSView) -> Int32 {
        let menu = NSMenu()
        menu.autoenablesItems = false
        let header = NSMenuItem(title: string(page, "title"), action: nil, keyEquivalent: "")
        header.image = communityPicture(page, size: 24)
        if #available(macOS 14.4, *) { header.subtitle = string(page, "subtitle") }
        else { header.toolTip = string(page, "subtitle") }
        header.isEnabled = false
        menu.addItem(header)
        menu.addItem(.separator())
        let rows = page["rows"] as? [CommunityData] ?? []
        for row in rows + [page["end"] as? CommunityData ?? [:]] {
            if row["active"] == nil { menu.addItem(.separator()) }
            let suffix = [string(row, "join"), string(row, "badge")].filter { !$0.isEmpty }.joined(separator: " ")
            let title = string(row, "title") + (suffix.isEmpty ? "" : "   " + suffix)
            let item = NSMenuItem(title: title, action: #selector(choose(_:)), keyEquivalent: "")
            item.target = self
            if #available(macOS 14.4, *) { item.subtitle = string(row, "detail") }
            else { item.toolTip = string(row, "detail") }
            item.isEnabled = row["disabled"] as? Bool != true
            item.tag = row["tag"] as? Int ?? 0
            item.state = row["active"] as? Bool == true ? .on : .off
            item.image = communityPicture(row, size: 24)
            menu.addItem(item)
        }
        menu.popUp(positioning: nil, at: anchor, in: host)
        return pending
    }

    func render(_ page: CommunityData, scale s: CGFloat) {
        let info = kind == 1
        let layout = CommunityLayout(bounds: canvas.bounds, scale: s)
        let width = canvas.bounds.width
        let title = string(page, "title")
        let key = string(page, "subject")
        let previous = subject == key ? scroll?.contentView.bounds.minY ?? 0 : 0
        subject = key
        canvas.subviews.forEach { $0.removeFromSuperview() }
        scroll = nil
        let rgb = page["accent"] as? [Int] ?? []
        let accent = rgb.count >= 3 ? NSColor(srgbRed: CGFloat(rgb[0])/255, green: CGFloat(rgb[1])/255, blue: CGFloat(rgb[2])/255, alpha: 1) : NSColor.controlAccentColor
        func label(_ parent: NSView, _ text: String, _ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ size: CGFloat, _ bold: Bool = false, _ color: NSColor = .secondaryLabelColor) {
            let v = NSTextField(labelWithString: text)
            v.font = .systemFont(ofSize: size*s, weight: bold ? .semibold : .regular)
            v.lineBreakMode = .byTruncatingTail
            v.textColor = color
            v.frame = NSRect(x: x, y: y, width: max(w, 1), height: (size+6)*s)
            parent.addSubview(v)
        }
        func picture(_ parent: NSView, _ row: CommunityData, _ x: CGFloat, _ y: CGFloat, _ size: CGFloat) {
            let v = NSImageView(frame: NSRect(x: x, y: y, width: size, height: size))
            v.image = communityPicture(row, size: size)
            v.imageScaling = .scaleProportionallyUpOrDown
            v.contentTintColor = accent
            v.wantsLayer = true
            v.layer?.cornerRadius = size/2
            v.layer?.masksToBounds = true
            parent.addSubview(v)
        }
        var buttons: [NSButton] = []
        func button(_ parent: NSView, _ row: CommunityData, _ text: String, _ rect: NSRect) {
            let b = NSButton(title: text, target: self, action: #selector(activate(_:)))
            b.tag = row["tag"] as? Int ?? 0
            b.isEnabled = row["disabled"] as? Bool != true
            b.frame = rect
            b.font = .systemFont(ofSize: 13*s, weight: .medium)
            b.contentTintColor = accent
            b.setAccessibilityLabel([text, string(row,"title"), string(row,"detail")].filter{ !$0.isEmpty }.joined(separator: " "))
            if text.isEmpty { b.isBordered = false }
            parent.addSubview(b)
            buttons.append(b)
        }
        if page["empty"] as? Bool == true {
            let block = NSTextField(wrappingLabelWithString: title + "\n\n" + string(page, "subtitle"))
            block.alignment = .center
            block.textColor = .secondaryLabelColor
            block.frame = NSRect(x: 20*s, y: canvas.bounds.midY - 42*s, width: max(1,width-40*s), height: 110*s)
            canvas.addSubview(block)
            return
        }
        let end = page["end"] as? CommunityData ?? [:]
        picture(canvas,page,12*s,10*s,40*s)
        let room = width - (info ? 72 : 110)*s
        label(canvas,title,60*s,9*s,room,15,true,.labelColor)
        label(canvas,string(page,"subtitle"),60*s,30*s,room,12)
        let body: FlippedCommunity
        var y: CGFloat = 0
        var x: CGFloat = 0
        let w: CGFloat
        if info {
            body = canvas
            y = layout.header.maxY
            x = 10*s
            w = max(1, width-20*s)
        } else {
            button(canvas,end,"",NSRect(x: width-44*s,y: 14*s,width: 32*s,height: 32*s))
            buttons.last?.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: string(end, "title"))
            let scroller = NSScrollView(frame: layout.body)
            scroller.hasVerticalScroller = true
            scroller.autohidesScrollers = true
            scroller.drawsBackground = false
            scroller.scrollerStyle = .overlay
            body = FlippedCommunity(frame: NSRect(origin: .zero,size: layout.body.size))
            w = layout.body.width
            scroller.documentView = body
            canvas.addSubview(scroller)
            scroll = scroller
        }
        let commands = page["buttons"] as? [CommunityData] ?? []
        if !commands.isEmpty {
            let size = min(190*s,(w+8*s)/CGFloat(commands.count)-8*s)
            for (i,command) in commands.enumerated() {
                button(body,command,string(command,"title"),NSRect(x: x+CGFloat(i)*(size+8*s), y:y, width:max(1,size), height:32*s))
            }
            y += 40*s
        }
        let h = descriptionHeight(page,width:w/s)*s
        if h > 0 {
            let text = NSTextField(wrappingLabelWithString: string(page,"description"))
            text.font = .systemFont(ofSize:13*s)
            text.textColor = .secondaryLabelColor
            text.isSelectable = true
            text.frame = NSRect(x:x,y:y,width:w,height:h-8*s)
            body.addSubview(text)
            y += h
        }
        for row in page["rows"] as? [CommunityData] ?? [] {
            let section = string(row,"section")
            if !section.isEmpty {
                label(body,section,x,y+4*s,w,13,true)
                y += 28*s
            }
            let join = string(row,"join")
            let stamp = string(row,"stamp")
            let badge = string(row,"badge")
            let side: CGFloat = (info ? 26 : 48)*s
            let rh: CGFloat = (info ? 36 : 68)*s
            let inset = side + 14*s
            let right: CGFloat = (join.isEmpty ? (info ? 0 : 80) : 88)*s
            picture(body,row,x,y+(rh-side)/2,side)
            label(body,string(row,"title"),x+inset,y+(info ? 8 : 12)*s,w-inset-right,13.5,!badge.isEmpty,.labelColor)
            if !info {
                label(body,string(row,"detail"),x+inset,y+36*s,w-inset-right,13)
                label(body,stamp,x+w-right,y+14*s,right,11.5)
                label(body,badge,x+w-32*s,y+36*s,30*s,12,true,row["muted"] as? Bool == true ? .secondaryLabelColor : accent)
            }
            let hit = join.isEmpty ? NSRect(x:x,y:y,width:w,height:rh) : NSRect(x:x+w-right,y:y+(rh-30*s)/2,width:right,height:30*s)
            button(body,row,join,hit)
            y += rh
        }
        if info {button(body,end,string(end,"title"),NSRect(x:x,y:y,width:w,height:32*s))}
        else {
            body.frame.size.height = max(y,layout.body.height)
            body.scroll(NSPoint(x:0,y:min(previous,max(0,y-layout.body.height))))
        }
        for (a,b) in zip(buttons,buttons.dropFirst()) { a.nextKeyView = b }
    }
}

@_cdecl("fs_community_sync")
func fsCommunitySync(_ raw: UnsafeMutableRawPointer, _ kind: Int32, _ ppp: Float,
                     _ rect: UnsafePointer<Float>, _ clip: UnsafePointer<Float>,
                     _ ptr: UnsafePointer<UInt8>, _ count: Int,
                     _ wake: @escaping @convention(c) () -> Void) -> Int32 {
    let root = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let old = root.subviews.first { ($0 as? CommunityView)?.kind == kind } as? CommunityView
    guard count > 0, let window = root.window else {
        old?.removeFromSuperview()
        return 0
    }
    let s = CGFloat(ppp)/window.backingScaleFactor
    func box(_ v: UnsafePointer<Float>) -> NSRect {
        NSRect(x: CGFloat(v[0])*s,y:CGFloat(v[1])*s,width:CGFloat(v[2])*s,height:CGFloat(v[3])*s)
    }
    let full = box(rect)
    var visible = full.intersection(box(clip))
    guard !visible.isEmpty else { old?.removeFromSuperview(); return 0 }
    let data = Data(bytes: ptr, count: count)
    let view = old ?? CommunityView()
    if kind == 2 {
        guard let page = try? JSONSerialization.jsonObject(with:data) as? CommunityData else { return 0 }
        return view.menu(page,anchor:NSPoint(x:full.minX,y:root.isFlipped ? full.maxY : root.bounds.height-full.maxY),host:root)
    }
    let frame = NSRect(x:full.minX-visible.minX,y:full.minY-visible.minY,width:full.width,height:full.height)
    if !root.isFlipped { visible.origin.y = root.bounds.height-visible.maxY }
    if old == nil {
        view.kind = kind
        view.clipsToBounds = true
        view.wake = wake
        view.addSubview(view.canvas)
        root.addSubview(view)
    }
    let changed = view.data != data
    let event = changed ? Int32(0) : view.pending
    view.pending = 0
    view.frame = visible
    let resized = view.canvas.frame.size != frame.size
    view.canvas.frame = frame
    if changed || resized || view.oldScale != s {
        guard let page = try? JSONSerialization.jsonObject(with:data) as? CommunityData else { view.removeFromSuperview(); return 0 }
        view.data = data
        view.oldScale = s
        view.render(page,scale:s)
    }
    return event
}
