import AppKit

// Rust calls this ABI synchronously on the window thread. Only owned strings,
// TextKit objects and the static event callback survive a frame.
private var historyAssociation: UInt8 = 0

@_cdecl("fs_history")
public func syncHistory(_ view: UnsafeMutableRawPointer, _ frame: UnsafePointer<FSHFrame>?,
                        _ state: UnsafeMutablePointer<FSHState>, _ notify: @escaping FSHNotify) -> Bool {
    let host = Unmanaged<NSView>.fromOpaque(view).takeUnretainedValue()
    let current = objc_getAssociatedObject(host, &historyAssociation) as? HistoryController
    state.pointee = FSHState()
    guard let frame, let window = host.window else {
        guard let current else { return false }
        current.hide()
        state.pointee = current.state
        return true
    }
    let controller = current ?? HistoryController(host: host)
    if current == nil {
        objc_setAssociatedObject(host, &historyAssociation, controller, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    controller.apply(frame.pointee, host: host, backing: window.backingScaleFactor, notify: notify)
    state.pointee = controller.state
    return true
}

@_cdecl("fs_history_remove")
public func removeHistory(_ view: UnsafeMutableRawPointer) {
    let host = Unmanaged<NSView>.fromOpaque(view).takeUnretainedValue()
    guard let controller = objc_getAssociatedObject(host, &historyAssociation) as? HistoryController else { return }
    controller.detach()
    objc_setAssociatedObject(host, &historyAssociation, nil, .OBJC_ASSOCIATION_ASSIGN)
}

final class HistoryController: NSObject {
    let scroll = NSScrollView(frame: .zero)
    let text = HistoryText()
    private let overlay = HistoryOverlay()
    private var applying = false
    private var edgeTop = false
    private var edgeBottom = false
    private var pinned = true
    private var rows: Int64 = 0
    private var pending = false
    #if FS_WHATS_DEMO
    var driving = false
    #endif

    init(host: NSView) {
        super.init()
        text.previewReady = { [weak self] in self?.scheduleFrost() }
        scroll.drawsBackground = false
        scroll.contentView.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = false
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.automaticallyAdjustsContentInsets = false
        scroll.documentView = text
        scroll.contentView.postsBoundsChangedNotifications = true
        scroll.setAccessibilityElement(true)
        scroll.setAccessibilityLabel("Mensajes")
        scroll.wantsLayer = true
        host.addSubview(scroll, positioned: .below, relativeTo: nil)
        host.addSubview(overlay, positioned: .above, relativeTo: scroll)
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification,
                           object: scroll.contentView)
        center.addObserver(self, selector: #selector(scheduleFrost), name: NSTextView.didChangeSelectionNotification,
                           object: text)
    }

    func hide() {
        scroll.isHidden = true
        overlay.isHidden = true
        text.discardCards(all: true)
        text.hideHover()
    }

    func detach() {
        NotificationCenter.default.removeObserver(self)
        hide()
        text.notify = nil
        overlay.notify = nil
        overlay.removeFromSuperview()
        scroll.removeFromSuperview()
    }

    var offset: CGFloat { scroll.contentView.bounds.minY }
    var minimum: CGFloat { -scroll.contentInsets.top }
    var maximum: CGFloat {
        max(minimum, text.frame.height - scroll.contentView.bounds.height + scroll.contentInsets.bottom)
    }

    func jump(_ y: CGFloat) {
        scroll.contentView.scroll(to: NSPoint(x: 0, y: min(max(y, minimum), maximum)))
        scroll.reflectScrolledClipView(scroll.contentView)
    }

    private func visibleRow(bottom: Bool = false) -> Int? {
        let y = bottom ? offset + scroll.contentView.bounds.height - scroll.contentInsets.bottom - 1
                       : offset + scroll.contentInsets.top
        return text.row(at: NSPoint(x: text.bounds.midX, y: y))?.location
    }

    private func visibleKey(bottom: Bool = false) -> UInt64 {
        visibleRow(bottom: bottom).map { text.key(at: $0) } ?? 0
    }

    var state: FSHState {
        FSHState(offset: offset, max_offset: maximum, messages: rows, at_bottom: pinned ? 1 : 0,
                 exists: 1, top_key: visibleKey(), bottom_key: visibleKey(bottom: true), video_visible: !scroll.isHidden && text.videoVisible ? 1 : 0)
    }

    @objc private func scrolled() {
        guard !applying, !scroll.isHidden, rows > 0 else { return }
        text.hideHover()
        text.discardCards()
        text.stopMotion()
        scheduleFrost()
        let newPinned = offset >= maximum - 4
        if pinned != newPinned {
            pinned = newPinned
            text.notify?(pinned ? 12 : 11, 0)
        }
        // Hysteresis prevents repeated fetches until Rust recentres the window.
        if offset - minimum > 4500 { edgeTop = false }
        if maximum - offset > 4500 { edgeBottom = false }
        if offset - minimum < 3000, !edgeTop {
            edgeTop = true
            text.notify?(13, Int64(bitPattern: visibleKey()))
        }
        if maximum - offset < 3000, !edgeBottom {
            edgeBottom = true
            text.notify?(14, Int64(bitPattern: visibleKey(bottom: true)))
        }
    }

    @objc private func scheduleFrost() {
        guard !pending else { return }
        pending = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.pending = false
            if !self.scroll.isHidden { self.overlay.refresh(self.text, scroll: self.scroll) }
        }
    }

    func apply(_ frame: FSHFrame, host: NSView, backing: CGFloat, notify: @escaping FSHNotify) {
        applying = true
        defer { applying = false }
        var f = frame
        let scale = f.ppp / backing
        // The composer can grow independently while editing a multiline draft.
        if let composer = host.subviews.first(where: {
            !$0.isHidden && $0.frame.height > 1 && NSStringFromClass(type(of: $0)) == "FSComposerGlass"
        }) {
            let top = (host.isFlipped ? composer.frame.minY : host.bounds.height - composer.frame.maxY) / scale
            let height = composer.frame.height / scale
            let end = f.y + f.h - f.inset_bottom
            let bottom = max(top + height, end)
            f.h = bottom - f.y
            f.inset_bottom = bottom - end
            f.bottom_band.shown = 1
            f.bottom_band.rect = (f.x, top - 24, f.w, height + 24)
            f.bottom_band.ease = 24
        }
        let area = historyRect((f.x, f.y, f.w, f.h), scale)
        var rect = area
        if !host.isFlipped { rect.origin.y = host.bounds.height - area.maxY }
        let top = f.inset_top * scale
        let bottom = f.inset_bottom * scale
        text.notify = notify
        text.playback(f)
        overlay.notify = notify
        let reopening = scroll.isHidden && f.hidden == 0
        scroll.isHidden = f.hidden != 0
        overlay.isHidden = scroll.isHidden
        if host.subviews.first !== scroll {
            host.addSubview(scroll, positioned: .below, relativeTo: nil)
            host.addSubview(overlay, positioned: .above, relativeTo: scroll)
        }
        let resized = scroll.frame != rect || top != scroll.contentInsets.top || bottom != scroll.contentInsets.bottom
        let changed = f.mode != 0
        if resized || changed {
            let anchor = pinned ? nil : visibleRow().map { (text.key(at: $0), text.lineY($0) - offset) }
            let width = text.bounds.width
            if resized {
                scroll.contentInsets = NSEdgeInsets(top: top, left: 0, bottom: bottom, right: 0)
                scroll.frame = rect
                scroll.tile()
                text.setFrameSize(NSSize(width: scroll.contentSize.width, height: text.frame.height))
                if abs(width - text.bounds.width) >= 1 { text.rewrap() }
            }
            if changed {
                if f.mode == 1 {
                    rows = 0
                    edgeTop = false
                    edgeBottom = false
                }
                autoreleasepool { text.update(f) }
                rows += Int64(f.item_count)
                if f.mode == 2, UnsafeBufferPointer(start: f.items, count: f.item_count)
                    .contains(where: { $0.own != 0 && $0.kind == 0 }) { pinned = true }
            }
            text.layout.ensureLayout(for: text.textContainer!)
            text.sizeToFit()
            if !pinned, let (key, delta) = anchor, let start = text.start(of: key) {
                jump(text.lineY(start) - delta)
            } else {
                jump(maximum)
            }
        }
        if f.scroll_bottom != 0 {
            jump(maximum)
        } else if f.scroll_key != 0, let start = text.start(of: f.scroll_key) {
            jump(text.lineY(start) - top - 8)
        } else if f.page != 0 {
            let step = scroll.contentView.bounds.height * 0.9 * CGFloat(f.page)
            jump(f.page == -2 ? minimum : f.page == 2 ? maximum : offset + step)
        }
        if scroll.isHidden {
            text.discardCards(all: true)
        } else if reopening {
            text.setNeedsDisplay(text.visibleRect)
        } else if resized || changed || f.scroll_bottom != 0 || f.scroll_key != 0 || f.page != 0 {
            text.discardCards()
        }
        if !scroll.isHidden { text.showMovie(f.movie) }
        if scroll.window?.isKeyWindow != true { text.stopMotion() }
        pinned = offset >= maximum - 4
        overlay.frame = host.bounds
        let bandsChanged = overlay.apply(f, scale: scale, area: area, scroll: scroll)
        if reopening || resized || changed || bandsChanged || f.scroll_bottom != 0 || f.scroll_key != 0 || f.page != 0 {
            scheduleFrost()
        }
        #if FS_WHATS_DEMO
        if !driving, rows > 0 { startProbe() }
        #endif
    }
}
