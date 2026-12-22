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
    private let row: UInt64
    private let source: Int
    private let clicked: PreviewOrigin.Place?
    private var observer: NSObjectProtocol?
    private var leaving = false
    override var canBecomeKey: Bool { true }

    init?(_ url: URL, over owner: NSWindow, openTitle: String, closeTitle: String, row: UInt64, card source: Int) {
        guard let content = owner.contentView,
              let preview = QLPreviewView(frame: .zero, style: .normal) else { return nil }
        self.url = url
        self.owner = owner
        self.row = row
        self.source = source
        clicked = PreviewOrigin.take(in: owner)
        super.init(contentRect: owner.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        isReleasedWhenClosed = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        animationBehavior = .none
        collectionBehavior = [.fullScreenAuxiliary]
        title = url.lastPathComponent
        appearance = owner.effectiveAppearance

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

    /// The attachment, wherever the chat has it now.
    private var origin: NSRect? {
        guard let owner else { return nil }
        return PreviewOrigin.locate(row, source, in: owner) ?? clicked?.current
    }

    func present() {
        guard let owner else { return }
        owner.addChildWindow(self, ordered: .above)
        makeKeyAndOrderFront(nil)
        makeFirstResponder(quickLook)
        Self.active = self
        PreviewMotion.fade(dim.layer, from: 0, to: 1, 0.2)
        PreviewMotion.grow(card.layer, card.frame, from: origin)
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
        PreviewMotion.fade(dim.layer, from: dim.layer?.presentation()?.opacity ?? 1, to: 0, 0.2)
        PreviewMotion.shrink(card.layer, card.frame, to: origin)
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
                            _ close: UnsafePointer<CChar>, _ row: UInt64, _ card: Int32) -> Bool {
    guard Thread.isMainThread else { return false }
    FilePreview.active?.dismiss(now: true)
    // A click that activates the app can precede the key-window notification.
    guard let owner = NSApp?.keyWindow ?? NSApp?.mainWindow
            ?? NSApp?.windows.first(where: { $0.isVisible && $0.canBecomeMain }),
          owner.attachedSheet == nil, owner.sheetParent == nil, !(owner is FilePreview),
          let panel = FilePreview(URL(fileURLWithFileSystemRepresentation: path, isDirectory: false, relativeTo: nil),
                                  over: owner, openTitle: String(cString: open), closeTitle: String(cString: close),
                                  row: row, card: Int(card))
    else { return false }
    panel.present()
    return true
}
