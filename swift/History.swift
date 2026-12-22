import AppKit

// Rust calls this ABI synchronously on the window thread. Only owned strings,
// TextKit objects and the static event callback survive a frame.
private var historyAssociation: UInt8 = 0

@_cdecl("fs_history")
public func syncHistory(_ view: UnsafeMutableRawPointer, _ frame: UnsafePointer<FSHFrame>?,
                        _ state: UnsafeMutablePointer<FSHState>, _ notify: @escaping FSHNotify,
                        _ inter: Bool = false) -> Bool {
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
    controller.setFont(inter ? .inter : .system)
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

// The host still draws floating panels. Use the very same regions for
// compositing and hit testing, including when two panels overlap.
// Keep the cutout above the scroll view's own gradient mask. Changing the
// header or composer geometry must never replace the mask for a popup.
final class HistorySurface: NSView {
    private var holes = [NSRect]()
    private var blocked = false
    override var isFlipped: Bool { true }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let local = convert(point, from: superview)
        guard !blocked, !holes.contains(where: { $0.contains(local) }) else { return nil }
        let target = super.hitTest(point)
        return target === self ? nil : target
    }

    func apply(_ f: FSHFrame, scale: CGFloat, frame rect: NSRect) {
        blocked = f.blocked != 0
        let opacity = 1 - CGFloat(f.shade.3) / 255
        if alphaValue != opacity { alphaValue = opacity }
        var regions = [NSRect]()
        if let raw = f.cutouts {
            for i in 0..<f.cutout_count {
                let p = raw.advanced(by: i * 4)
                regions.append(historyRect((p[0], p[1], p[2], p[3]), scale))
            }
        }
        guard regions != holes || frame != rect else { return }
        holes = regions
        frame = rect
        guard !holes.isEmpty else { layer?.mask = nil; return }
        var path = CGPath(rect: bounds, transform: nil)
        for hole in holes {
            path = path.subtracting(CGPath(rect: hole, transform: nil))
        }
        let mask = CAShapeLayer()
        mask.frame = bounds
        mask.path = path
        layer?.mask = mask
    }
}

final class HistoryController: NSObject {
    let scroll = NSScrollView(frame: .zero)
    private let surface = HistorySurface()
    let text = HistoryText()

    func setFont(_ fonts: HistoryFonts) {
        guard text.fonts !== fonts else { return }
        text.fonts = fonts
        overlay.setFont(fonts)
    }

    private let overlay = HistoryOverlay()
    private var keyMonitor: Any?
    private var applying = false
    private var edgeTop = false
    private var edgeBottom = false
    private var pinned = true
    private var rows: Int64 = 0
    private var pending = false
    private var pendingPreview: NSRect?
    private var tail = true
    #if FS_WHATS_DEMO
    var driving = false
    #endif

    init(host: NSView) {
        super.init()
        text.previewReady = { [weak self] rect in self?.queueFrost(preview: rect) }
        scroll.drawsBackground = false
        scroll.contentView.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.hasVerticalScroller = true
        scroll.verticalScrollElasticity = .allowed
        scroll.horizontalScrollElasticity = .none
        scroll.usesPredominantAxisScrolling = true
        scroll.hasHorizontalScroller = false
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.automaticallyAdjustsContentInsets = false
        scroll.documentView = text
        scroll.contentView.postsBoundsChangedNotifications = true
        scroll.setAccessibilityElement(true)
        scroll.wantsLayer = true
        surface.wantsLayer = true
        surface.addSubview(scroll)
        surface.addSubview(overlay)
        host.addSubview(surface, positioned: .below, relativeTo: nil)
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification,
                           object: scroll.contentView)
        center.addObserver(self, selector: #selector(scheduleFrost), name: NSTextView.didChangeSelectionNotification,
                           object: text)
    }

    // A local monitor also sees Control-2 while the native editor owns
    // first responder. Leave text editing, marked text and sheets alone.
    private func watchKeys(_ enabled: Bool) {
        if enabled && keyMonitor == nil {
            keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                guard let self, let window = self.scroll.window, window.isKeyWindow,
                      event.window === window, window.attachedSheet == nil,
                      (window.firstResponder as? NSTextInputClient)?.hasMarkedText() != true,
                      let action = self.text.navigation(event) else { return event }
                self.text.notify?(42, action)
                return nil
            }
        } else if !enabled, let monitor = keyMonitor {
            NSEvent.removeMonitor(monitor)
            keyMonitor = nil
        }
    }

    deinit {
        if let monitor = keyMonitor { NSEvent.removeMonitor(monitor) }
    }

    func hide() {
        watchKeys(false)
        text.focusMessage(0)
        scroll.isHidden = true
        scroll.setAccessibilityLabel(nil)
        overlay.isHidden = true
        overlay.releaseBuffers()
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
        surface.removeFromSuperview()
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

    // Keep a visible cursor stationary, including under variable-height
    // media. The glass header and composer cover part of the clip view.
    private func revealCursor() {
        guard let rect = text.cursorRect else { return }
        let top = scroll.contentInsets.top + 4
        let end = scroll.contentView.bounds.height - scroll.contentInsets.bottom - 4
        if rect.minY < offset + top || rect.height > end - top {
            jump(rect.minY - top)
        } else if rect.maxY > offset + end {
            jump(rect.maxY - end)
        }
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
        text.refreshChecks()
        text.refreshChoices()
        text.refreshCarousels()
        scheduleFrost()
        showNewest()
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

    private func showNewest() {
        overlay.showNewest(rows > 0 && (!tail || maximum - offset > 160))
    }

    @objc private func scheduleFrost() { queueFrost(preview: nil) }

    private func queueFrost(preview: NSRect?) {
        // A scroll, selection or layout change always overrides a partial refresh.
        if pending {
            if let dirty = pendingPreview { pendingPreview = preview.map { dirty.union($0) } }
            return
        }
        pendingPreview = preview
        pending = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.pending = false
            if !self.scroll.isHidden { self.overlay.refresh(self.text, scroll: self.scroll, preview: self.pendingPreview) }
        }
    }

    func apply(_ frame: FSHFrame, host: NSView, backing: CGFloat, notify: @escaping FSHNotify) {
        applying = true
        defer { applying = false }
        var f = frame
        text.autoDownload = f.auto_download != 0
        let scale = f.ppp / backing
        // The composer can grow independently while editing a multiline draft.
        let eventHost = (host as? WorkspaceCanvas)?.eventHost ?? host
        if let composer = eventHost.subviews.first(where: {
            !$0.isHidden && $0.frame.height > 1 && NSStringFromClass(type(of: $0)) == "FSComposerGlass"
        }) {
            let top = (eventHost.isFlipped ? composer.frame.minY : eventHost.bounds.height - composer.frame.maxY) / scale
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
        let rect = area
        surface.apply(f, scale: scale, frame: host.bounds)
        let top = f.inset_top * scale
        let bottom = f.inset_bottom * scale
        text.notify = notify
        text.playback(f)
        PreviewOrigin.history = text
        overlay.notify = notify
        let reopening = scroll.isHidden && f.hidden == 0
        scroll.isHidden = f.hidden != 0
        let listLabel: String? = scroll.isHidden || f.list_label.len == 0 ? nil : f.list_label.string
        if scroll.accessibilityLabel() != listLabel {
            scroll.setAccessibilityLabel(listLabel)
        }
        overlay.isHidden = scroll.isHidden

        if host.subviews.first !== surface {
            host.addSubview(surface, positioned: .below, relativeTo: nil)
        }
        let blockingChanged = text.blocked != (f.blocked != 0)
        let selectionChanged = text.interaction(f)
        let resized = selectionChanged || scroll.frame != rect || top != scroll.contentInsets.top || bottom != scroll.contentInsets.bottom
        let changed = f.mode != 0
        if resized || changed {
            let anchor = pinned ? nil : visibleRow().map { (text.key(at: $0), text.lineY($0) - offset) }
            let width = text.bounds.width
            if resized {
                scroll.contentInsets = NSEdgeInsets(top: top, left: 0, bottom: bottom, right: 0)
                scroll.frame = rect
                scroll.tile()
                text.setFrameSize(NSSize(width: scroll.contentSize.width, height: text.frame.height))
                if selectionChanged || abs(width - text.bounds.width) >= 1 { text.rewrap() }
            }
            if changed {
                if resized { f.reuse_count = 0 }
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
            text.fitTranscript(height: max(0, scroll.contentView.bounds.height - top - bottom))
            if !pinned, let (key, delta) = anchor, let start = text.start(of: key) {
                jump(text.lineY(start) - delta)
            } else {
                jump(maximum)
            }
        }
        watchKeys(!scroll.isHidden && !text.blocked)
        text.focusMessage(scroll.isHidden || text.blocked ? 0 : f.cursor)
        if text.cursor != 0 && host.window?.firstResponder === text && f.scroll_key != 0 {
            host.window?.makeFirstResponder(eventHost)
        }
        if f.scroll_bottom != 0 {
            jump(maximum)
        } else if f.scroll_key != 0 && f.scroll_key == f.cursor && text.cursor != 0 {
            revealCursor()
        } else if f.scroll_key != 0, let start = text.start(of: f.scroll_key) {
            jump(text.lineY(start) - top - 8)
        } else if f.page != 0 {
            let step = scroll.contentView.bounds.height * 0.9 * CGFloat(f.page)
            let target = f.page == -2 ? minimum : f.page == 2 ? maximum : offset + step
            if abs(f.page) == 1 && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                NSAnimationContext.runAnimationGroup { context in
                    context.duration = 0.17
                    context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
                    scroll.contentView.animator().setBoundsOrigin(
                        NSPoint(x: 0, y: min(max(target, minimum), maximum)))
                }
            } else { jump(target) }
        }
        if scroll.isHidden {
            overlay.releaseBuffers()
            text.discardCards(all: true)
        } else if reopening {
            text.setNeedsDisplay(text.visibleRect)
        } else if resized || changed || f.scroll_bottom != 0 || f.scroll_key != 0 || f.page != 0 {
            text.discardCards()
        }
        if !scroll.isHidden { text.showMovie(f.movie) }
        if scroll.window?.isKeyWindow != true { text.stopMotion() }
        pinned = offset >= maximum - 4
        overlay.frame = surface.bounds
        if !scroll.isHidden {
            if resized || changed || text.selecting || f.scroll_bottom != 0 || f.scroll_key != 0 || f.page != 0 {
                text.refreshChecks()
            }
            if blockingChanged || reopening || resized || changed || f.scroll_bottom != 0 || f.scroll_key != 0 || f.page != 0 {
                text.refreshChoices()
                text.refreshCarousels()
            }
            if f.highlight != 0 { text.flash(f.highlight) }
        }
        let bandsChanged = overlay.apply(f, scale: scale, area: area, scroll: scroll)
        tail = f.tail != 0
        showNewest()
        if reopening || resized || changed || bandsChanged || f.scroll_bottom != 0 || f.scroll_key != 0 || f.page != 0 {
            scheduleFrost()
        }
        #if FS_WHATS_DEMO
        if !driving, rows > 0 { startProbe() }
        #endif
    }
}
