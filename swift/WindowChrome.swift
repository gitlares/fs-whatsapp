import AppKit

// The host hit-tests the header after AppKit has dispatched mouseDown.
// currentEvent can already be a trackpad pressure event by then. Retain
// only the latest down in this window until its header claims it.
private var chromeKey: UInt8 = 0

// NSWindow frames and NSScreen.visibleFrame are already in the same
// coordinate space, including monitors above and left of the main one.
func recoveredOrigin(frame: NSRect, screens: [NSRect]) -> NSPoint? {
    guard let primary = screens.first, !frame.isEmpty else { return nil }
    let handle = NSPoint(x: frame.minX + 16, y: frame.maxY - 14)
    guard !screens.contains(where: { $0.contains(handle) }) else { return nil }
    let x = max(primary.minX, primary.midX - frame.width / 2)
    let top = min(primary.maxY, primary.midY + frame.height / 2)
    return NSPoint(x: x.rounded(), y: (top - frame.height).rounded())
}

private final class WindowChrome {
    private var monitor: Any?
    private var down: NSEvent?

    init(window: NSWindow) {
        if !window.isMiniaturized,
           let origin = recoveredOrigin(frame: window.frame, screens: NSScreen.screens.map({ $0.visibleFrame })) {
            window.setFrameOrigin(origin)
        }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self, weak window] event in
            if let window, event.window === window {
                self?.down = event
            }
            return event
        }
    }

    deinit {
        if let monitor { NSEvent.removeMonitor(monitor) }
    }

    func press(in window: NSWindow, held: Bool) {
        guard let event = down else { return }
        down = nil
        guard event.window === window, !window.styleMask.contains(.fullScreen) else { return }
        guard event.clickCount == 2 else {
            if held { window.performDrag(with: event) }
            return
        }
        // Resize after the current layout pass. AppKit handles Fill as
        // part of window dragging. Never turn an unknown setting into Zoom.
        DispatchQueue.main.async { [weak window] in
            guard let window, window.isVisible, !window.styleMask.contains(.fullScreen) else { return }
            let defaults = UserDefaults.standard
            let legacy = defaults.bool(forKey: "AppleMiniaturizeOnDoubleClick")
            switch defaults.string(forKey: "AppleActionOnDoubleClick") ?? (legacy ? "Minimize" : "Maximize") {
            case "Minimize": window.performMiniaturize(nil)
            case "Maximize": window.performZoom(nil)
            default: break
            }
        }
    }
}

@_cdecl("fs_window_chrome_press")
public func pressWindowChrome(_ number: Int, _ held: Bool) {
    guard Thread.isMainThread, let window = NSApp.window(withWindowNumber: number),
          let chrome = objc_getAssociatedObject(window, &chromeKey) as? WindowChrome else { return }
    chrome.press(in: window, held: held)
}

@_cdecl("fs_window_chrome")
public func alignWindowChrome(_ raw: UnsafeMutableRawPointer, _ height: Double,
                              _ inset: UnsafeMutablePointer<Double>) -> Int {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    guard let window = host.window else { return 0 }
    guard !window.styleMask.contains(.fullScreen) else {
        inset.pointee = 0
        return 0
    }
    if objc_getAssociatedObject(window, &chromeKey) == nil {
        objc_setAssociatedObject(window, &chromeKey, WindowChrome(window: window), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    guard let close = window.standardWindowButton(.closeButton),
          let row = close.superview, let strip = row.superview else { return window.windowNumber }

    // Both the button row and its enclosing hit region must reach the
    // bottom of the header. Keep AppKit's horizontal extents unchanged.
    let h = CGFloat(height.rounded())
    var frame = strip.frame
    frame.origin.y = window.frame.height - h
    frame.size.height = h
    if strip.frame != frame { strip.frame = frame }
    frame = row.frame
    frame.origin.y = 0
    frame.size.height = h
    if row.frame != frame { row.frame = frame }

    // Shift the cluster as a unit. System spacing varies by macOS release.
    let dx = 16 - close.frame.minX
    func position(_ button: NSButton) {
        let origin = NSPoint(x: button.frame.minX + dx, y: (h - button.frame.height) / 2)
        if button.frame.origin != origin { button.setFrameOrigin(origin) }
    }
    position(close)
    if let minimize = window.standardWindowButton(.miniaturizeButton) { position(minimize) }
    if let zoom = window.standardWindowButton(.zoomButton) {
        position(zoom)
        inset.pointee = Double(zoom.frame.maxX + 14)
    }
    return window.windowNumber
}
