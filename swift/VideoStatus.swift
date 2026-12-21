import AppKit
import CoreVideo
import CoreText

private var statusMovieKey: UInt8 = 0

/// Presentation only. The Updates card still owns clicks, keyboard and playback.
private final class StatusMovieView: NSView {
    private let picture = CALayer()
    private var serial: UInt64 = 0
    private var retained: CVPixelBuffer?

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        picture.contentsGravity = .resizeAspect
        layer?.addSublayer(picture)
        setAccessibilityElement(false)
    }

    required init?(coder: NSCoder) { nil }

    func present(_ movie: FSHMovie) {
        if picture.frame != bounds { picture.frame = bounds }
        guard serial != movie.serial else { return }
        serial = movie.serial
        retained = nil
        if let ptr = movie.surface {
            let buffer = Unmanaged<CVPixelBuffer>.fromOpaque(ptr).takeUnretainedValue()
            if CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA,
               let surface = CVPixelBufferGetIOSurface(buffer)?.takeUnretainedValue() {
                retained = buffer
                picture.contents = surface
                return
            }
        }
        picture.contents = HistoryMovie.frame(movie)?.cgImage(forProposedRect: nil, context: nil, hints: nil)
    }
}


public typealias StatusCallback = @convention(c) (UInt64,Int32,Double,UnsafePointer<UInt8>?,Int)->Void

@_cdecl("fs_status")
public func showStatus(_ raw: UnsafeMutableRawPointer, _ token: UInt64, _ bytes: UnsafePointer<UInt8>,
                        _ count: Int, _ clip: UnsafePointer<FSHMovie>?, _ notify: @escaping StatusCallback) {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    var previous = objc_getAssociatedObject(host, &statusMovieKey) as? StatusPane
    if let old = previous, count == 0 || old.token != token {
        if let view = host.window?.firstResponder as? NSView, view.isDescendant(of: old) {
            host.window?.makeFirstResponder(host)
        }
        old.removeFromSuperview()
        objc_setAssociatedObject(host, &statusMovieKey, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        previous = nil
    }
    guard count > 0 else { return }
    let payload = Data(bytes:bytes,count:count)
    let pane = previous ?? StatusPane(token: token, notify: notify)
    if pane.updateMovieOnly(payload,clip?.pointee,host.bounds) { return }
    guard let info = try? JSONSerialization.jsonObject(with:payload) as? [String:Any] else { return }
    if previous == nil {
        objc_setAssociatedObject(host, &statusMovieKey, pane, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        host.addSubview(pane)
    }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    pane.show(info, clip?.pointee, host)
    CATransaction.commit()
}

private final class StatusPane: NSView, NSTextViewDelegate, NSTextFieldDelegate {
    override var isFlipped: Bool { true }
    let token: UInt64
    let notify: StatusCallback
    private var data = [String:Any]()
    private var buttons = [Int:NSButton]()
    private var labels = [String:NSTextField]()
    private let card = NSView()
    private let picture = NSImageView()
    private let avatar = NSImageView()
    private var requests = [String:PhotoRequest]()
    private var sources = [String:String]()
    private var movie: StatusMovieView?
    private var seek: NSSlider?
    private var editor: NSTextView?
    private var caption: NSTextField?
    private var scroll: NSScrollView?
    private var track = [NSView]()
    private var previousData = Data()
    private var wasPlaying: UInt8 = 0
    private var hostBounds: NSRect = .zero

    /// During playback the decoder can advance without changing any of the
    /// labels, controls or layout. Avoid rebuilding them at frame rate.
    func updateMovieOnly(_ bytes:Data, _ frame:FSHMovie?, _ bounds:NSRect) -> Bool {
        defer {
            previousData = bytes
            wasPlaying = frame?.playing ?? 0
            hostBounds = bounds
        }
        guard let frame, let movie, frame.playing == wasPlaying, previousData == bytes, bounds == hostBounds else { return false }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        movie.present(frame)
        seek?.doubleValue = Double(frame.progress)
        CATransaction.commit()
        return true
    }

    private var composingPicture: Bool { !string("path").isEmpty && string("mode") == "compose" }
    private func string(_ k: String) -> String { data[k] as? String ?? "" }
    private func number(_ k: String) -> CGFloat { CGFloat((data[k] as? NSNumber)?.doubleValue ?? 0) }
    private func rect(_ k: String) -> NSRect {
        guard let a = data[k] as? [NSNumber], a.count == 4 else { return .zero }
        return NSRect(x:a[0].doubleValue,y:a[1].doubleValue,width:a[2].doubleValue,height:a[3].doubleValue)
    }
    private func color(_ key: String) -> NSColor {
        guard let c = data[key] as? [NSNumber], c.count == 4 else { return .labelColor }
        return NSColor(srgbRed:c[0].doubleValue/255, green:c[1].doubleValue/255, blue:c[2].doubleValue/255, alpha:c[3].doubleValue/255)
    }
    private func fill(_ value: Int) -> NSColor {
        NSColor(srgbRed:CGFloat(value >> 16 & 255)/255, green:CGFloat(value >> 8 & 255)/255,
                blue:CGFloat(value & 255)/255, alpha:CGFloat(value >> 24 & 255)/255)
    }
    init(token: UInt64, notify: @escaping StatusCallback) {
        self.token = token
        self.notify = notify
        super.init(frame:.zero)
        wantsLayer = true
        card.wantsLayer = true
        card.layer?.cornerRadius = 10
        addSubview(card)
        for v in [picture,avatar] {
            v.imageScaling = .scaleProportionallyUpOrDown
            addSubview(v)
        }
        avatar.wantsLayer = true
        avatar.layer?.cornerRadius = 20
        avatar.layer?.masksToBounds = true
    }
    required init?(coder:NSCoder) { nil }

    private func emit(_ kind: Int, _ value: Double = 0) {
        let text = (kind == 4 || kind == 8) ? (caption?.stringValue ?? editor?.string ?? "") : ""
        Array(text.utf8).withUnsafeBufferPointer { notify(token,Int32(kind),value,$0.baseAddress,$0.count) }
    }
    func textDidChange(_ notification: Notification) { labels["placeholder"]?.isHidden = editor?.string.isEmpty != true; emit(4) }
    func controlTextDidChange(_ obj: Notification) { emit(4) }
    @objc private func action(_ button:NSButton) {
        if button.tag >= 20 { emit(5,Double(button.tag)) }
        else { emit(button.tag) }
    }
    @objc private func scrub(_ sender:NSSlider) { emit(11,sender.doubleValue) }

    @discardableResult
    private func button(_ id:Int, _ symbol:String, _ title:String, _ frame:NSRect) -> NSButton {
        let button = buttons[id] ?? NSButton(title:"",target:self,action:#selector(action(_:)))
        if button.superview == nil {
            buttons[id] = button
            button.tag = id
            button.isBordered = false
            addSubview(button)
        }
        button.frame = frame
        button.toolTip = title
        button.setAccessibilityLabel(title)
        button.contentTintColor = color("ink")
        button.image = symbol.isEmpty ? nil : NSImage(systemSymbolName:symbol,accessibilityDescription:title)
        button.title = symbol.isEmpty ? title : ""
        button.isHidden = false
        return button
    }
    @discardableResult
    private func label(_ key:String, _ text:String, _ size:CGFloat, _ frame:NSRect, _ bold:Bool = false) -> NSTextField {
        let v = labels[key] ?? NSTextField(wrappingLabelWithString:"")
        if v.superview == nil { labels[key] = v; addSubview(v) }
        v.stringValue = text
        v.alignment = .center
        v.font = .systemFont(ofSize:size,weight:bold ? .semibold : .regular)
        v.textColor = color("ink")
        v.frame = frame
        v.isHidden = false
        return v
    }
    private func photo(_ key:String,_ v:NSImageView,_ frame:NSRect,_ limit:Int) {
        let path = string(key)
        v.isHidden = path.isEmpty
        v.frame = frame
        guard sources[key] != path else { return }
        sources[key] = path
        requests[key] = nil
        v.image = nil
        if !path.isEmpty {
            requests[key] = PhotoRequest(path:path,limit:limit) { [weak v] cg, size in
                if let cg { v?.image = NSImage(cgImage:cg,size:size) }
            }
        }
    }
    func show(_ data:[String:Any],_ frame: FSHMovie?,_ host:NSView) {
        self.data = data
        let r = rect("rect"), scale = number("scale"), header = rect("header"), area = rect("card")
        self.frame = NSRect(x:r.minX*scale,y:host.isFlipped ? r.minY*scale : host.bounds.height-r.maxY*scale,
                            width:r.width*scale,height:r.height*scale)
        bounds = NSRect(origin:.zero,size:r.size)
        layer?.backgroundColor = color("panel").cgColor
        let mode = string("mode"), compose = mode == "compose", count = Int(number("count")), index = Int(number("index"))
        card.frame = area
        card.layer?.backgroundColor = (data["color"] != nil ? fill(Int(number("color"))) : color("surface")).cgColor
        card.isHidden = mode == "empty"
        if mode == "empty" {
            label("title",string("title"),18,NSRect(x:10,y:bounds.midY-30,width:bounds.width-20,height:24),true)
            label("message",string("message"),14,NSRect(x:20,y:bounds.midY,width:bounds.width-40,height:80)).textColor = color("secondary")
            return
        }
        let x:CGFloat = compose ? 16 : 64
        photo("avatar",avatar,NSRect(x:14,y:header.midY-20,width:40,height:40),96)
        if !compose && avatar.isHidden {
            avatar.isHidden = false
            avatar.layer?.backgroundColor = color("avatarColor").cgColor
            avatar.image = NSImage(systemSymbolName:"person.fill",accessibilityDescription:string("title"))
            avatar.contentTintColor = .white
        }
        label("title",string("title"),15,NSRect(x:x,y:header.midY-(compose ? 10:19),width:header.width-x-60,height:20),true).alignment = .left
        button(1,"xmark",string("close"),NSRect(x:header.width-48,y:header.midY-18,width:36,height:36))
        let inner = area.insetBy(dx:20,dy:20)
        if compose {
            composer(area,inner)
            return
        }
        let stamp = label("stamp",string("stamp"),12,NSRect(x:x,y:header.midY+2,width:header.width-x-60,height:18))
        stamp.alignment = .left
        stamp.textColor = color("secondary")
        while track.count < count {
            let segment = NSView()
            segment.wantsLayer = true
            addSubview(segment)
            track.append(segment)
        }
        let step = (area.width+4)/CGFloat(max(count,1))
        for (i,v) in track.enumerated() {
            v.isHidden = i >= count
            v.frame = NSRect(x:area.minX+CGFloat(i)*step,y:area.minY-15,width:max(1,step-4),height:3)
            v.layer?.backgroundColor = color(i <= index ? "accent" : "secondary").cgColor
        }
        if mode == "text" {
            textView(inner,edit:false)
        } else {
            let title = string("text")
            var room = inner
            if !title.isEmpty {
                let caption = label("text",title,14,inner)
                let h = min(inner.height/2,ceil(caption.cell?.cellSize(forBounds:inner).height ?? 20))
                caption.frame = NSRect(x:inner.minX,y:inner.maxY-h,width:inner.width,height:h)
                room.size.height -= h+8
            }
            if mode == "image" { photo("path",picture,room,1920) }
            if mode == "video" {
                picture.isHidden = true
                requests["path"] = nil
                if !string("path").isEmpty { transport(room,frame) }
            }
            let message = string("message")
            label("message",message,14,NSRect(x:room.minX,y:room.midY-18,width:room.width,height:22)).isHidden = message.isEmpty
            button(9,"arrow.clockwise",string("retry"),NSRect(x:room.midX-18,y:room.midY+8,width:36,height:36)).isHidden = string("retry").isEmpty
        }
        for (id,icon,key,left,visible) in [(2,"chevron.left","previous",area.minX+8,index>0),(3,"chevron.right","next",area.maxX-44,index+1<count)] {
            let arrow = button(id,icon,string(key),NSRect(x:left,y:area.midY-18,width:36,height:36))
            arrow.wantsLayer = true
            arrow.layer?.cornerRadius = 18
            arrow.layer?.backgroundColor = NSColor.black.withAlphaComponent(0.35).cgColor
            arrow.contentTintColor = .white
            arrow.isHidden = !visible
        }
    }

    private func textView(_ frame:NSRect, edit:Bool) {
        if scroll == nil {
            let wrapper = NSScrollView()
            wrapper.drawsBackground = false
            wrapper.hasVerticalScroller = true
            wrapper.scrollerStyle = .overlay
            let field = NSTextView(frame:frame)
            field.isRichText = false
            field.drawsBackground = false
            field.isEditable = edit
            field.isSelectable = edit
            field.isVerticallyResizable = true
            field.autoresizingMask = .width
            field.textContainer?.widthTracksTextView = true
            field.font = .systemFont(ofSize:edit ? 18 : 22,weight:.semibold)
            field.textColor = .white
            field.insertionPointColor = .white
            field.string = string("text")
            field.alignment = .center
            field.setAccessibilityLabel(string("placeholder"))
            if edit { field.delegate = self }
            wrapper.documentView = field
            addSubview(wrapper)
            editor = field
            scroll = wrapper
        }
        guard let field = editor, let wrapper = scroll else { return }
        if wrapper.frame != frame {
            wrapper.frame = frame
            field.minSize = wrapper.contentSize
            field.setFrameSize(NSSize(width:wrapper.contentSize.width,height:max(field.frame.height,wrapper.contentSize.height)))
        }
        if !edit,let container = field.textContainer,let layout = field.layoutManager {
            layout.ensureLayout(for:container)
            let h = ceil(layout.usedRect(for:container).height)
            field.textContainerInset = NSSize(width:0,height:max(0,(frame.height-h)/2))
            field.setFrameSize(NSSize(width:frame.width,height:max(h,frame.height)))
        }
        if edit {
            let hint = label("placeholder",string("placeholder"),18,NSRect(x:frame.minX,y:frame.minY,width:frame.width,height:24))
            hint.textColor = NSColor.white.withAlphaComponent(0.65)
            hint.isHidden = !field.string.isEmpty
        }
    }
    private func composer(_ area:NSRect,_ inner:NSRect) {
        let y = area.maxY+12
        if composingPicture {
            photo("path",picture,inner,1920)
            button(7,"trash",string("remove"),NSRect(x:area.minX,y:y,width:36,height:36))
            if caption == nil {
                let field = NSTextField(string:string("text"))
                field.placeholderString = string("placeholder")
                field.delegate = self
                addSubview(field)
                caption = field
            }
            caption?.frame = NSRect(x:area.minX+48,y:y+5,width:area.width-96,height:26)
        } else {
            textView(inner,edit:true)
            let colors = data["colors"] as? [Int] ?? [], names = data["names"] as? [String] ?? []
            let step = min(32,(area.width-84)/CGFloat(max(1,colors.count)))
            for (i,c) in colors.enumerated() {
                let swatch = button(c,"circle.fill",names[i],NSRect(x:area.minX+CGFloat(i)*step,y:y,width:step,height:36))
                swatch.contentTintColor = fill(c)
                swatch.symbolConfiguration = NSImage.SymbolConfiguration(pointSize:20,weight:.regular)
                swatch.state = c == Int(number("color")) ? .on : .off
                swatch.image = NSImage(systemSymbolName:swatch.state == .on ? "checkmark.circle.fill" : "circle.fill",accessibilityDescription:names[i])
            }
            button(6,"photo",string("add"),NSRect(x:area.maxX-78,y:y,width:36,height:36))
        }
        let post = button(8,"paperplane.fill",string("post"),NSRect(x:area.maxX-36,y:y,width:36,height:36))
        post.isEnabled = (data["posting"] as? Bool) != true && (composingPicture || !string("text").trimmingCharacters(in:.whitespacesAndNewlines).isEmpty)
        post.contentTintColor = color("accent")
    }

    private func transport(_ room:NSRect,_ frame:FSHMovie?) {
        if movie == nil {
            let view = StatusMovieView(frame:.zero)
            addSubview(view)
            movie = view
        }
        let body = NSRect(x:room.minX,y:room.minY,width:room.width,height:max(0,room.height-36))
        movie?.frame = body
        movie?.present(frame ?? FSHMovie())
        button(10,"", "",body).setAccessibilityLabel(string("play"))
        let bar = NSRect(x:room.midX-number("controls")/2,y:room.maxY-32,width:number("controls"),height:32)
        button(14,frame?.playing == 1 ? "pause.fill" : "play.fill",string("play"),NSRect(x:bar.minX,y:bar.minY,width:28,height:32)).tag = 10
        let t:CGFloat = bar.width < 220 ? 0 : 78
        label("time",string("time"),11,NSRect(x:bar.minX+28,y:bar.minY+9,width:t,height:16)).isHidden = t == 0
        if seek == nil {
            let v = NSSlider(value:0,minValue:0,maxValue:1,target:self,action:#selector(scrub(_:)))
            v.isContinuous = false
            addSubview(v)
            seek = v
        }
        seek?.frame = NSRect(x:bar.minX+32+t,y:bar.minY+5,width:max(1,bar.width-110-t),height:22)
        seek?.doubleValue = Double(frame?.progress ?? 0)
        button(12,"",string("speed"),NSRect(x:bar.maxX-74,y:bar.minY,width:44,height:32))
        button(13,frame?.muted == 1 ? "speaker.slash" : "speaker.wave.2",string("sound"),NSRect(x:bar.maxX-30,y:bar.minY,width:30,height:32))
    }
}

// CoreText can be exercised by offline fixtures without constructing a window.
@_cdecl("fs_status_rtl")
public func statusReadsRightToLeft(_ bytes: UnsafePointer<UInt8>, _ length: Int) -> Bool {
    let string = String(decoding: UnsafeBufferPointer(start:bytes,count:length), as: UTF8.self)
    let line = CTLineCreateWithAttributedString(NSAttributedString(string:string))
    let starts = string.split(separator:" ").map { word in
        CTLineGetOffsetForStringIndex(line,word.startIndex.utf16Offset(in:string),nil)
    }
    return starts.count > 1 && zip(starts, starts.dropFirst()).allSatisfy { $0.0 > $0.1 }
}
