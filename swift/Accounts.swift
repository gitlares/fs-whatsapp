import AppKit
import ImageIO

private struct AccountSnapshot: Decodable {
    struct Row: Decodable {
        let name, detail, access, bell: String
        let picture: String?
        let current, muted: Bool
        let unread: Int
    }
    let rows: [Row]
    let add, mute, unmute: String
}

private typealias AccountEvent = @convention(c) (Int32, Int32) -> Void

// Popovers are transient. Only keep the snapshot while the menu is open.
private final class AccountPicker: NSViewController, NSPopoverDelegate {
    static var active: NSPopover?
    let snapshot: AccountSnapshot
    let event: AccountEvent
    weak var popover: NSPopover?
    weak var host: NSView?

    init(snapshot: AccountSnapshot, event: @escaping AccountEvent) {
        self.snapshot = snapshot
        self.event = event
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { nil }

    private func avatar(_ path: String?) -> NSImage? {
        if let path,
           let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
           let thumb = CGImageSourceCreateThumbnailAtIndex(source, 0, [
               kCGImageSourceCreateThumbnailFromImageAlways: true,
               kCGImageSourceCreateThumbnailWithTransform: true,
               kCGImageSourceThumbnailMaxPixelSize: 64
           ] as CFDictionary) {
            return NSImage(cgImage: thumb, size: NSSize(width: 32, height: 32))
        }
        return NSImage(systemSymbolName: "person.crop.circle.fill", accessibilityDescription: nil)
    }

    private func label(_ text: String, _ frame: NSRect, secondary: Bool = false) -> NSTextField {
        let field = NSTextField(labelWithString: text)
        field.frame = frame
        field.lineBreakMode = .byTruncatingTail
        field.font = .systemFont(ofSize: secondary ? 12 : 13.5, weight: secondary ? .regular : .semibold)
        field.textColor = secondary ? .secondaryLabelColor : .labelColor
        field.setAccessibilityElement(false)
        return field
    }

    override func loadView() {
        let height = CGFloat(snapshot.rows.count * 48 + 42)
        let body = NSView(frame: NSRect(x: 0, y: 0, width: 292, height: height))
        for (i, row) in snapshot.rows.enumerated() {
            let y = height - CGFloat((i+1)*48) - 4
            let frame = NSRect(x: 6, y: y, width: 280, height: 48)
            let plate = NSView(frame: frame)
            if row.current {
                plate.wantsLayer = true
                plate.layer?.cornerRadius = 6
                plate.layer?.backgroundColor = NSColor.quaternaryLabelColor.cgColor
            }
            let picture = NSImageView(frame: NSRect(x: 8, y: 8, width: 32, height: 32))
            picture.image = avatar(row.picture)
            picture.imageScaling = .scaleProportionallyUpOrDown
            picture.wantsLayer = true
            picture.layer?.cornerRadius = 16
            picture.layer?.masksToBounds = true
            picture.setAccessibilityElement(false)
            plate.addSubview(picture)
            plate.addSubview(label(row.name, NSRect(x: 50, y: row.detail.isEmpty ? 15 : 23, width: 150, height: 18)))
            if !row.detail.isEmpty {
                plate.addSubview(label(row.detail, NSRect(x: 50, y: 6, width: 150, height: 16), secondary: true))
            }
            if row.current || row.unread > 0 {
                let count = label(row.current ? "✓" : String(row.unread), NSRect(x: 200, y: 14, width: 40, height: 20))
                count.alignment = .center
                count.textColor = row.muted ? .secondaryLabelColor : .controlAccentColor
                plate.addSubview(count)
            }
            let button = NSButton(title: "", target: self, action: #selector(pick(_:)))
            button.isBordered = false
            button.frame = NSRect(x: 0, y: 0, width: 242, height: 48)
            button.tag = i
            button.setAccessibilityLabel(row.access)
            button.setAccessibilityValue(row.current)
            button.toolTip = row.name
            plate.addSubview(button)
            let bell = NSButton(image: symbol(row.muted), target: self, action: #selector(toggle(_:)))
            bell.tag = i
            bell.isBordered = false
            bell.setButtonType(.toggle)
            bell.state = row.muted ? .on : .off
            bell.toolTip = row.bell
            bell.setAccessibilityLabel(row.bell)
            bell.frame = NSRect(x: 244, y: 10, width: 28, height: 28)
            plate.addSubview(bell)
            body.addSubview(plate)
        }
        let add = NSButton(title: snapshot.add, target: self, action: #selector(addAccount))
        add.image = NSImage(systemSymbolName: "plus", accessibilityDescription: nil)
        add.imagePosition = .imageLeading
        add.frame = NSRect(x: 6, y: 6, width: 280, height: 28)
        add.isBordered = false
        body.addSubview(add)
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 292, height: min(height, 430)))
        scroll.hasVerticalScroller = height > 430
        scroll.drawsBackground = false
        scroll.documentView = body
        body.scroll(NSPoint(x: 0, y: max(0, height - 430)))
        view = scroll
        preferredContentSize = scroll.frame.size
    }

    override func cancelOperation(_ sender: Any?) { popover?.close() }

    func popoverDidClose(_ notification: Notification) {
        guard AccountPicker.active === popover else { return }
        AccountPicker.active = nil
        event(0, 0)
    }

    @objc private func pick(_ sender: NSButton) {
        event(Int32(sender.tag), 2)
        popover?.close()
    }

    @objc private func addAccount() {
        event(0, 1)
        popover?.close()
    }

    private func symbol(_ muted: Bool) -> NSImage {
        NSImage(systemSymbolName: muted ? "bell.slash" : "bell", accessibilityDescription: nil) ?? NSImage()
    }

    @objc private func toggle(_ sender: NSButton) {
        let muted = sender.state == .on
        sender.image = symbol(muted)
        sender.toolTip = muted ? snapshot.unmute : snapshot.mute
        sender.setAccessibilityLabel(sender.toolTip)
        event(Int32(sender.tag), muted ? 3 : 4)
    }
}

@_cdecl("fs_account_dismiss")
func fsAccountDismiss() {
    let previous = AccountPicker.active
    AccountPicker.active = nil
    previous?.close()
}

@_cdecl("fs_account_picker")
func fsAccountPicker(_ ptr: UnsafeMutableRawPointer, _ anchor: UnsafePointer<Double>,
                     _ bytes: UnsafePointer<UInt8>, _ count: Int,
                     _ callback: @escaping @convention(c) (Int32, Int32) -> Void) {
    fsAccountDismiss()
    let host = Unmanaged<NSView>.fromOpaque(ptr).takeUnretainedValue()
    guard let window = host.window,
          let snapshot = try? JSONDecoder().decode(AccountSnapshot.self, from: Data(bytes: bytes, count: count)) else {
        callback(0, 0)
        return
    }
    let k = anchor[4] / window.backingScaleFactor
    var rect = NSRect(x: anchor[0]*k, y: anchor[1]*k, width: anchor[2]*k, height: anchor[3]*k)
    if !host.isFlipped { rect.origin.y = host.bounds.height - rect.maxY }
    let controller = AccountPicker(snapshot: snapshot, event: callback)
    let menu = NSPopover()
    controller.popover = menu
    controller.host = host
    menu.contentViewController = controller
    menu.delegate = controller
    menu.behavior = .transient
    menu.animates = !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    AccountPicker.active = menu
    menu.show(relativeTo: rect, of: host, preferredEdge: .maxX)
    if !menu.isShown { fsAccountDismiss(); callback(0, 0) }
}

#if FS_WHATS_DEMO
// Both the login card and the transient switcher are outside the renderer.
func overlayNativeView(_ view: NSView, in host: NSView, on bytes: UnsafeMutablePointer<UInt8>,
                       width: UInt32, height: UInt32) {
    guard let window = view.window, let parent = host.window,
          let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
    view.cacheDisplay(in: view.bounds, to: rep)
    guard let image = rep.cgImage, let cg = CGContext(data: bytes, width: Int(width), height: Int(height),
              bitsPerComponent: 8, bytesPerRow: Int(width)*4, space: CGColorSpaceCreateDeviceRGB(),
              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue)
    else { return }
    let visible = window.convertToScreen(view.convert(view.bounds, to: nil))
    let base = parent.convertToScreen(host.convert(host.bounds, to: nil))
    let scale = parent.backingScaleFactor
    let rect = CGRect(x: (visible.minX-base.minX)*scale, y: (visible.minY-base.minY)*scale,
                      width: visible.width*scale, height: visible.height*scale)
    cg.draw(image, in: rect.integral)
}

@_cdecl("fs_accounts_overlay")
func fsAccountOverlay(_ bytes: UnsafeMutablePointer<UInt8>, _ width: UInt32, _ height: UInt32) {
    guard let controller = AccountPicker.active?.contentViewController as? AccountPicker,
          let host = controller.host, let view = controller.view.window?.contentView else { return }
    overlayNativeView(view, in: host, on: bytes, width: width, height: height)
}
#endif
