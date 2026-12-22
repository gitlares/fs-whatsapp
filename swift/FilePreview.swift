import AppKit
import QuickLookUI

// One local file over its own window: Quick Look on a card that grows from the
// attachment that was clicked. The chat stays in place behind a dim layer. No
// shared preview panel or data source can outlive the attachment or its account.

private final class PreviewDim: NSView {
    var dismiss: (() -> Void)?
    override var mouseDownCanMoveWindow: Bool { false }
    override func mouseDown(with event: NSEvent) { dismiss?() }
    override func rightMouseDown(with event: NSEvent) {}
    override func scrollWheel(with event: NSEvent) {}
}

final class FilePreview: NSPanel {
    static weak var active: FilePreview?
    private weak var owner: NSWindow?
    private let url: URL
    private let dim = PreviewDim()
    private let card = NSView()
    private let body = NSView()
    private let heading = NSTextField(labelWithString: "")
    private let done = NSButton()
    private let open = NSButton()
    private var quickLook: QLPreviewView?
    private var origin: NSRect?
    private var observer: NSObjectProtocol?
    private var leaving = false
    override var canBecomeKey: Bool { true }

    init?(_ url: URL, over owner: NSWindow, openTitle: String, closeTitle: String) {
        guard let content = owner.contentView,
              let preview = QLPreviewView(frame: .zero, style: .normal) else { return nil }
        self.url = url
        self.owner = owner
        super.init(contentRect: owner.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        isReleasedWhenClosed = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        animationBehavior = .none
        collectionBehavior = [.fullScreenAuxiliary]
        title = url.lastPathComponent
        appearance = owner.effectiveAppearance
        origin = PreviewOrigin.take(in: owner)?.rect

        dim.frame = content.bounds
        dim.autoresizingMask = [.width, .height]
        dim.wantsLayer = true
        dim.layer?.backgroundColor = NSColor.black.withAlphaComponent(0.35).cgColor
        dim.dismiss = { [weak self] in self?.dismiss() }
        content.addSubview(dim, positioned: .above, relativeTo: nil)

        let root = NSView()
        root.wantsLayer = true
        contentView = root
        card.wantsLayer = true
        card.shadow = NSShadow()
        card.layer?.shadowOpacity = 0.35
        card.layer?.shadowRadius = 24
        card.layer?.shadowOffset = CGSize(width: 0, height: -8)
        root.addSubview(card)
        body.wantsLayer = true
        body.layer?.cornerRadius = 16
        body.layer?.masksToBounds = true
        effectiveAppearance.performAsCurrentDrawingAppearance {
            body.layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
        }
        card.addSubview(body)
        heading.stringValue = title
        heading.font = .systemFont(ofSize: 13, weight: .semibold)
        heading.alignment = .center
        heading.lineBreakMode = .byTruncatingMiddle
        heading.toolTip = title
        done.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: closeTitle)
        done.toolTip = closeTitle
        done.action = #selector(cancelOperation(_:))
        done.keyEquivalent = "\u{1b}"
        open.image = NSImage(systemSymbolName: "arrow.up.right.square", accessibilityDescription: openTitle)
        open.toolTip = openTitle
        open.action = #selector(openElsewhere(_:))
        for button in [done, open] {
            button.target = self
            button.isBordered = false
            button.imagePosition = .imageOnly
            button.contentTintColor = .secondaryLabelColor
            body.addSubview(button)
        }
        body.addSubview(heading)
        preview.autostarts = false
        preview.shouldCloseWithWindow = false
        body.addSubview(preview)
        quickLook = preview
        arrange()
        preview.previewItem = url as NSURL
        observer = NotificationCenter.default.addObserver(forName: NSWindow.didResizeNotification,
            object: owner, queue: .main) { [weak self] _ in
            // The attachment moved with the layout. Leave by fading.
            self?.origin = nil
            self?.arrange()
        }
    }

    private func arrange() {
        guard let owner else { return }
        setFrame(owner.frame, display: false)
        let area = NSRect(origin: .zero, size: owner.frame.size)
        let size = NSSize(width: min(900, area.width*0.94).rounded(), height: (area.height*0.92).rounded())
        card.frame = NSRect(x: ((area.width-size.width)/2).rounded(), y: ((area.height-size.height)/2).rounded(),
                            width: size.width, height: size.height)
        body.frame = card.bounds
        card.layer?.shadowPath = CGPath(roundedRect: card.bounds, cornerWidth: 16, cornerHeight: 16, transform: nil)
        let top = size.height-44
        done.frame = NSRect(x: 10, y: top+7, width: 30, height: 30)
        open.frame = NSRect(x: size.width-40, y: top+7, width: 30, height: 30)
        heading.frame = NSRect(x: 48, y: top+13, width: max(0, size.width-96), height: 18)
        quickLook?.frame = NSRect(x: 0, y: 0, width: size.width, height: top)
    }

    /// The card at the size and place of the clicked attachment.
    private var folded: CATransform3D {
        let from = card.frame
        let anchor = card.layer?.anchorPoint ?? .zero
        let to = origin ?? from
        let scale = origin == nil ? 0.94 : min(0.9, max(0.12, to.width/max(1, from.width)))
        // NSView layers normally turn about their corner, not their middle.
        let dx = to.midX-from.midX + (0.5-anchor.x)*from.width*(1-scale)
        let dy = to.midY-from.midY + (0.5-anchor.y)*from.height*(1-scale)
        return CATransform3DConcat(CATransform3DMakeScale(scale, scale, 1), CATransform3DMakeTranslation(dx, dy, 0))
    }

    func present() {
        guard let owner else { return }
        owner.addChildWindow(self, ordered: .above)
        makeKeyAndOrderFront(nil)
        makeFirstResponder(quickLook)
        Self.active = self
        fade(dim.layer, from: 0, to: 1, 0.2)
        fade(card.layer, from: 0, to: 1, 0.14)
        if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            let grow = CASpringAnimation(perceptualDuration: 0.34, bounce: 0.08)
            grow.keyPath = "transform"
            grow.fromValue = folded
            grow.toValue = CATransform3DIdentity
            grow.duration = grow.settlingDuration
            card.layer?.add(grow, forKey: "preview")
        }
    }

    private func fade(_ layer: CALayer?, from: Float, to: Float, _ duration: Double) {
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = from
        fade.toValue = to
        fade.duration = duration
        fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
        layer?.opacity = to
        layer?.add(fade, forKey: "fade")
    }

    /// `now` skips the animation: the app lock must not leave a file on screen.
    func dismiss(now: Bool = false) {
        if now { finish(); return }
        guard !leaving else { return }
        leaving = true
        if Self.active === self { Self.active = nil }
        ignoresMouseEvents = true
        owner?.makeKey()
        CATransaction.begin()
        CATransaction.setCompletionBlock { self.finish() }
        // Start from what is on screen, so closing mid-way does not jump.
        let shown = card.layer?.presentation()
        fade(dim.layer, from: dim.layer?.presentation()?.opacity ?? 1, to: 0, 0.2)
        fade(card.layer, from: shown?.opacity ?? 1, to: 0, 0.2)
        if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            let shrink = CABasicAnimation(keyPath: "transform")
            shrink.fromValue = shown?.transform ?? CATransform3DIdentity
            shrink.toValue = folded
            shrink.duration = 0.2
            shrink.timingFunction = CAMediaTimingFunction(controlPoints: 0.3, 0, 0.2, 1)
            card.layer?.transform = folded
            card.layer?.add(shrink, forKey: "preview")
        }
        CATransaction.commit()
    }

    private func finish() {
        guard let preview = quickLook else { return }
        quickLook = nil
        if Self.active === self { Self.active = nil }
        if let observer { NotificationCenter.default.removeObserver(observer) }
        dim.removeFromSuperview()
        preview.close()
        let wasKey = isKeyWindow
        owner?.removeChildWindow(self)
        orderOut(nil)
        close()
        if wasKey { owner?.makeKey() }
    }

    @objc private func openElsewhere(_ sender: Any?) {
        NSWorkspace.shared.open(url)
        dismiss()
    }
    override func cancelOperation(_ sender: Any?) { dismiss() }
    override func performClose(_ sender: Any?) { dismiss() }
    override func mouseDown(with event: NSEvent) {
        if !card.frame.contains(event.locationInWindow) { dismiss() }
    }
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
           event.charactersIgnoringModifiers == "w" {
            dismiss()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}

@_cdecl("fs_preview_active")
public func filePreviewActive(_ dismiss: Bool) -> Bool {
    guard Thread.isMainThread else { return false }
    if dismiss { FilePreview.active?.dismiss(now: true) }
    return !dismiss && FilePreview.active != nil
}

@_cdecl("fs_whats_preview")
public func showFilePreview(_ path: UnsafePointer<CChar>, _ open: UnsafePointer<CChar>,
                            _ close: UnsafePointer<CChar>) -> Bool {
    guard Thread.isMainThread else { return false }
    FilePreview.active?.dismiss(now: true)
    // A click that activates the app can precede the key-window notification.
    guard let owner = NSApp?.keyWindow ?? NSApp?.mainWindow
            ?? NSApp?.windows.first(where: { $0.isVisible && $0.canBecomeMain }),
          owner.attachedSheet == nil, owner.sheetParent == nil, !(owner is FilePreview),
          let panel = FilePreview(URL(fileURLWithFileSystemRepresentation: path, isDirectory: false, relativeTo: nil),
                                  over: owner, openTitle: String(cString: open), closeTitle: String(cString: close))
    else { return false }
    panel.present()
    return true
}
