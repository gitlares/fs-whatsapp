import AppKit

private struct NoticeData: Decodable {
    struct Banner: Decodable {
        let rect: [CGFloat]
        let text, svg: String
        let color: UInt32
        let retry: String?
    }
    struct Message: Decodable {
        let text: String
        let error: Bool
        let created: TimeInterval // age when Rust serialized the snapshot
    }
    let area: [CGFloat]
    let bottom: CGFloat
    let lifetime: TimeInterval
    let banner: Banner?
    let messages: [Message]
    let colors: [UInt32]
    let copy, dismiss: String
}

private final class NoticeStack: NSView {
    override var isFlipped: Bool { true }
}

private typealias NoticeClick = @convention(c) (UInt64, Int32, Int) -> Void

// One overlay in the main window, above the native transcript and accessory
// views. Empty space never consumes a click or wheel event.
private final class WindowNotices: NSView {
    static weak var active: WindowNotices?
    private var notify: NoticeClick?
    private var serial: UInt64 = 0
    private var stack: NoticeStack?
    private var overflow: NSScrollView?
    override var isFlipped: Bool { true }

    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let target = super.hitTest(point) else { return nil }
        if target is NSButton { return target }
        if let overflow, let stack, target.isDescendant(of: overflow) {
            if target is NSScroller { return target }
            let local = stack.convert(point, from: superview)
            if stack.subviews.contains(where: { $0.frame.contains(local) }) { return overflow }
        }
        return nil
    }

    @objc private func clicked(_ sender: NSButton) {
        if sender.tag == 0 { notify?(serial, 0, 0) }
        else { notify?(serial, sender.tag > 0 ? 1 : 2, abs(sender.tag)-1) }
    }

    func update(_ data: NoticeData?, _ host: NSView, _ scale: CGFloat, _ ticket: UInt64,
                _ callback: @escaping NoticeClick) {
        if let data {
            serial = ticket
            notify = callback
            subviews.forEach { $0.removeFromSuperview() }
            overflow = nil
            stack = nil
            bounds = NSRect(x:data.area[0], y:data.area[1], width:data.area[2], height:data.area[3])
            let colors = data.colors.map(ink)
            let top = data.banner.map { banner($0, colors) } ?? bounds.minY
            if !data.messages.isEmpty { messages(data, colors, top) }
        }
        let box = bounds
        frame = NSRect(x: box.minX * scale, y: host.isFlipped ? box.minY * scale : host.bounds.height - box.maxY * scale,
                       width: box.width * scale, height: box.height * scale)
        bounds = box
        if host.subviews.last !== self { host.addSubview(self, positioned:.above, relativeTo:nil) }
    }

    private func banner(_ model: NoticeData.Banner, _ colors: [NSColor]) -> CGFloat {
        let b = model.rect
        let row = NSView(frame:NSRect(x:b[0], y:b[1], width:b[2], height:b[3]))
        row.wantsLayer = true
        row.layer?.backgroundColor = colors[0].cgColor
        addSubview(row)
        let icon = NSImageView(frame:NSRect(x:14, y:(b[3]-15)/2, width:15, height:15))
        icon.image = NSImage(data:Data(model.svg.utf8))
        icon.image?.isTemplate = true
        icon.contentTintColor = ink(model.color)
        row.addSubview(icon)
        var end = b[2]-14
        if let retry = model.retry {
            let button = NSButton(title:retry, target:self, action:#selector(clicked(_:)))
            button.tag = 0
            button.image = NSImage(systemSymbolName:"arrow.clockwise", accessibilityDescription:nil)
            button.imagePosition = .imageLeading
            button.sizeToFit()
            end -= button.frame.width
            button.setFrameOrigin(NSPoint(x:end, y:(b[3]-button.frame.height)/2))
            row.addSubview(button)
            end -= 8
        }
        let label = NSTextField(labelWithString:model.text)
        label.textColor = colors[1]
        label.font = .systemFont(ofSize:13, weight:.medium)
        label.maximumNumberOfLines = 1
        label.lineBreakMode = .byTruncatingTail
        label.toolTip = model.text
        label.frame = NSRect(x:37, y:(b[3]-18)/2, width:max(0,end-37), height:18)
        row.addSubview(label)
        return row.frame.maxY
    }

    private func messages(_ data: NoticeData, _ colors: [NSColor], _ top: CGFloat) {
        let document = NoticeStack()
        let limit = min(max(bounds.width - 150, 80), 360)
        var height: CGFloat = 0
        var width: CGFloat = 0
        for (index, item) in data.messages.enumerated() {
            let text = NSTextField(wrappingLabelWithString:item.text)
            text.font = .systemFont(ofSize:13.5, weight:.medium)
            text.textColor = colors[1]
            text.maximumNumberOfLines = 0
            text.preferredMaxLayoutWidth = limit
            let size = text.sizeThatFits(NSSize(width:limit,height:CGFloat.greatestFiniteMagnitude))
            let w = 52 + ceil(size.width) + (item.error ? 74 : 0)
            let h = max(ceil(size.height),26) + 20
            let body = NSView()
            let card = historyGlassSurface(body)
            roundHistoryGlass(card,12)
            card.frame = NSRect(x:0,y:height,width:w,height:h)
            body.frame = card.bounds
            let icon = NSImageView(frame:NSRect(x:14,y:(h-16)/2,width:16,height:16))
            icon.image = NSImage(systemSymbolName:item.error ? "exclamationmark.circle" : "checkmark.circle",
                                 accessibilityDescription:nil)
            icon.contentTintColor = item.error ? colors[3] : colors[2]
            body.addSubview(icon)
            text.frame = NSRect(x:38,y:(h-size.height)/2,width:ceil(size.width),height:size.height)
            body.addSubview(text)
            if item.error {
                for (symbol, name, tag, right) in [("doc.on.doc",data.copy,index+1,78),("xmark",data.dismiss,-index-1,40)] {
                    let button = historyButton(symbol,name,target:self,action:#selector(clicked(_:)),tag:tag)
                    button.setAccessibilityLabel(name)
                    button.contentTintColor = colors[4]
                    button.frame = NSRect(x:w-CGFloat(right), y:(h-26)/2, width:26, height:26)
                    body.addSubview(button)
                }
            }
            document.addSubview(card)
            if !item.error && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                // Let the compositor fade transient confirmations while Rust sleeps.
                card.wantsLayer = true
                let fade = CAKeyframeAnimation(keyPath:"opacity")
                fade.values = [0,1,1,0]
                fade.keyTimes = [0,NSNumber(value:0.15/data.lifetime),NSNumber(value:1-0.4/data.lifetime),1]
                fade.duration = data.lifetime
                fade.beginTime = CACurrentMediaTime()-item.created
                fade.fillMode = .forwards
                fade.isRemovedOnCompletion = false
                card.layer?.add(fade, forKey:"fade")
            }
            height += h + 8
            width = max(width,w)
        }
        height -= 8
        for card in document.subviews {
            card.setFrameOrigin(NSPoint(x:width-card.frame.width,y:card.frame.minY))
        }
        let bottom = min(bounds.maxY-8, data.bottom)
        let available = max(1,bottom-top-12)
        let box = NSRect(x:bounds.maxX-width-20,y:bottom-min(height,available),width:width,height:min(height,available))
        stack = document
        if height > available {
            let scroll = NSScrollView(frame:box)
            scroll.hasVerticalScroller = true
            scroll.scrollerStyle = .overlay
            scroll.drawsBackground = false
            document.frame = NSRect(x:0,y:0,width:width,height:height)
            scroll.documentView = document
            addSubview(scroll)
            document.scroll(NSPoint(x:0,y:height-available))
            overflow = scroll
        } else {
            document.frame = box
            addSubview(document)
        }
    }
}

@_cdecl("fs_notices_update")
func fsNoticesUpdate(_ raw: UnsafeMutableRawPointer, _ bytes: UnsafePointer<UInt8>, _ count: Int,
                     _ ppp: Double, _ serial: UInt64,
                     _ notify: @escaping @convention(c) (UInt64, Int32, Int) -> Void) -> Bool {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    guard let window = host.window else { fsNoticesClose(); return false }
    if WindowNotices.active?.superview !== host { fsNoticesClose() }
    let view = WindowNotices.active ?? WindowNotices(frame:host.bounds)
    let model: NoticeData?
    if count == 0 { model = nil }
    else { model = try? JSONDecoder().decode(NoticeData.self, from:Data(bytes:bytes,count:count)) }
    guard model != nil || (count == 0 && view.superview === host) else { fsNoticesClose(); return false }
    view.update(model,host,ppp/window.backingScaleFactor,serial,notify)
    WindowNotices.active = view
    return true
}

@_cdecl("fs_notices_close")
func fsNoticesClose() {
    WindowNotices.active?.removeFromSuperview()
    WindowNotices.active = nil
}
