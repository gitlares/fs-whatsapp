import AppKit

// NSApplication owns event dispatch. Background work only schedules the next
// update. The callback borrows the Rust session until fs_run_window returns.
public typealias FSUpdate = @convention(c) (UnsafeMutableRawPointer, UnsafeMutableRawPointer,
                                           UnsafeMutablePointer<Double>, UnsafePointer<CChar>?) -> UInt32

private final class ChatRoot: NSView {
    override var isFlipped: Bool { true }
    var dragging = false
    var files: [String] = []
    weak var owner: WindowSession?
    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        dragging = sender.draggingPasteboard.canReadObject(forClasses: [NSURL.self],
                                            options: [.urlReadingFileURLsOnly: true])
        owner?.schedule()
        return dragging ? .copy : []
    }
    override func draggingExited(_ sender: NSDraggingInfo?) { dragging = false; owner?.schedule() }
    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        dragging = false
        defer { owner?.schedule() }
        guard let urls = sender.draggingPasteboard.readObjects(forClasses: [NSURL.self],
                  options: [.urlReadingFileURLsOnly: true]) as? [URL], !urls.isEmpty else { return false }
        files.append(contentsOf: urls.map(\.path))
        return true
    }
    override func mouseDown(with event: NSEvent) {
        guard let window, convert(event.locationInWindow, from: nil).y < 60 else { return }
        pressWindowChrome(window, event)
    }
    override func viewDidChangeEffectiveAppearance() { super.viewDidChangeEffectiveAppearance(); owner?.schedule() }
}

@MainActor private final class WindowSession: NSObject, NSWindowDelegate, NSApplicationDelegate {
    static weak var current: WindowSession?
    let window: NSWindow
    let root = ChatRoot()
    let context: UnsafeMutableRawPointer
    let update: FSUpdate
    var timer: Timer?
    var closing = false, quitting = false, ended = false
    var queued = false, updating = false, changed = false
    var generation = 0.0
    var point: NSPoint?
    var monitor: Any?
    init(_ config: UnsafePointer<Double>, _ context: UnsafeMutableRawPointer, _ update: @escaping FSUpdate) {
        self.context = context
        self.update = update
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: config[0], height: config[1]),
                          styleMask: [.titled,.closable,.miniaturizable,.resizable,.fullSizeContentView],
                          backing: .buffered, defer: false)
        super.init()
        window.isReleasedWhenClosed = false
        window.title = config[4] != 0 ? "FS Whats Demo" : "FS Whats"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.isOpaque = false
        window.backgroundColor = .clear
        window.minSize = NSSize(width: 720, height: 300)
        window.contentView = root
        root.owner = self
        root.registerForDraggedTypes([.fileURL])
        window.delegate = self
        if config[2].isFinite, config[3].isFinite, let screen = NSScreen.screens.first {
            window.setFrameTopLeftPoint(NSPoint(x: screen.frame.minX + config[2], y: screen.frame.maxY - config[3]))
        } else { window.center() }
        if config[5] != 0 { window.zoom(nil) }
    }
    func windowShouldClose(_ sender: NSWindow) -> Bool { closing = true; schedule(); return false }
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        quitting = true; schedule(); return .terminateCancel
    }
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        window.makeKeyAndOrderFront(nil); schedule(); return true
    }
    func windowDidResize(_ n: Notification) { schedule() }
    func windowDidMove(_ n: Notification) { schedule(0.15) }
    func applicationDidBecomeActive(_ notification: Notification) { schedule() }
    func applicationDidResignActive(_ notification: Notification) { schedule() }
    func windowDidBecomeKey(_ n: Notification) { schedule() }
    func windowDidResignKey(_ n: Notification) { schedule() }
    func windowDidMiniaturize(_ n: Notification) { schedule() }
    func windowDidDeminiaturize(_ n: Notification) { schedule() }
    func windowDidEnterFullScreen(_ n: Notification) { schedule() }
    func windowDidExitFullScreen(_ n: Notification) { schedule() }
    func windowDidChangeBackingProperties(_ n: Notification) { schedule() }

    func schedule(_ delay: Double = 0) {
        guard !ended, !queued else { return }
        if delay <= 0 {
            queued = true
            DispatchQueue.main.async { [weak self] in
                guard let self else {return}
                self.queued = false
                self.draw()
            }
        } else if delay.isFinite {
            let date = Date(timeIntervalSinceNow: delay)
            if let timer, timer.fireDate <= date {return}
            timer?.invalidate()
            let next = Timer(fire: date, interval: 0, repeats: false) { [weak self] _ in
                MainActor.assumeIsolated { self?.timer = nil; self?.schedule() }
            }
            timer = next
            RunLoop.main.add(next, forMode: .common)
        }
    }
    func draw() {
        guard !ended, !updating else {return}
        updating = true
        defer { updating = false }
        autoreleasepool {
            var flags = 0
            if !NSApp.isActive || !window.isKeyWindow || window.isMiniaturized {flags |= 1}
            if window.isMiniaturized {flags |= 2}
            if window.styleMask.contains(.fullScreen) {flags |= 4}
            if NSApp.effectiveAppearance.bestMatch(from: [.aqua,.darkAqua]) == .darkAqua {flags |= 8}
            if closing {flags |= 16}
            if quitting {flags |= 32}
            if changed {flags |= 64}
            if root.dragging {flags |= 128}
            if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion || NSWorkspace.shared.isVoiceOverEnabled {flags |= 256}
            if let editor = window.firstResponder as? NSTextView, editor.isFieldEditor {flags |= 512}
            var args: [Double] = [root.bounds.width,root.bounds.height,window.backingScaleFactor,Double(flags),
                ProcessInfo.processInfo.systemUptime,generation,Double(point?.x ?? .nan),Double(point?.y ?? .nan),.infinity]
            changed = false; point = nil
            let urls = root.files
            root.files.removeAll()
            let drops = (try? JSONEncoder().encode(urls)) ?? Data()
            let command = String(decoding: drops, as: UTF8.self).withCString {
                update(context,Unmanaged.passUnretained(root).toOpaque(),&args,$0)
            }
            if command & 2 != 0 || closing || quitting {
                ended = true
                NSApp.stop(nil)
                if let event = NSEvent.otherEvent(with: .applicationDefined, location: .zero,
                    modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: 0, context: nil, subtype: 0, data1: 0, data2: 0) {
                    NSApp.postEvent(event, atStart: true)
                }
                return
            }
            if command & 1 != 0 {window.makeKeyAndOrderFront(nil); NSApp.activate(ignoringOtherApps: true)}
            if command & 12 != 0 && (command & 4 != 0) != window.styleMask.contains(.fullScreen) {
                window.toggleFullScreen(nil)
            }
            schedule(args[8])
        }
    }
    func run(_ finish: @convention(c) (UnsafeMutableRawPointer) -> Void) {
        let old = NSApp.delegate
        WindowSession.current = self
        NSApp.delegate = self
        defer {
            ended = true
            timer?.invalidate()
            FSWindowKeys.remove()
            if let monitor {NSEvent.removeMonitor(monitor)}
            finish(context)
            WindowSession.current = nil
            NSApp.delegate = old
            window.delegate = nil
            window.orderOut(nil)
            window.close()
        }
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown,.rightMouseDown,.otherMouseDown,
            .keyDown,.scrollWheel,.leftMouseUp,.leftMouseDragged]) { [weak self] event in
            guard let self, event.window === self.window else {return event}
            // The transcript's NSScrollView owns momentum and edge notifications.
            // Don't rebuild a whole Rust frame on each trackpad sample.
            if event.type == .scrollWheel,
               let hit = self.root.hitTest(self.root.superview?.convert(event.locationInWindow, from: nil) ?? event.locationInWindow),
               hit.enclosingScrollView?.documentView is HistoryText {
                if !self.changed { self.changed = true; self.schedule(0.25) }
                return event
            }
            self.changed = true
            if event.type == .leftMouseDown || event.type == .rightMouseDown {
                self.point = self.root.convert(event.locationInWindow, from:nil)
            }
            if event.type == .keyDown || self.point != nil {self.generation += 1}
            self.schedule()
            return event
        }
        FSWindowKeys.install(window: window) { [weak self] in self?.schedule() }
        window.makeKeyAndOrderFront(nil)
        schedule()
        NSApp.run()
    }
}

@_cdecl("fs_menu_bar_only")
@MainActor public func setMenuBarOnly(_ enabled: Bool) {
    let app = NSApplication.shared
    let policy: NSApplication.ActivationPolicy = enabled ? .accessory : .regular
    guard app.activationPolicy() != policy else { return }
    let key = app.keyWindow
    if app.setActivationPolicy(policy), let key, key.isVisible {
        app.activate(ignoringOtherApps: true)
        key.makeKeyAndOrderFront(nil)
    }
}

@_cdecl("fs_run_window")
@MainActor public func runChatWindow(_ parameters: UnsafePointer<Double>,_ ctx: UnsafeMutableRawPointer,
                                      _ update: @escaping FSUpdate,
                                      _ finish: @convention(c) (UnsafeMutableRawPointer) -> Void) {
    autoreleasepool {
        _ = NSApplication.shared
        WindowSession(parameters,ctx,update).run(finish)
    }
}

@_cdecl("fs_schedule_window")
public func scheduleChatWindow(_ delay: Double) {
    let due = ProcessInfo.processInfo.systemUptime + delay
    DispatchQueue.main.async {
        WindowSession.current?.schedule(max(0,due - ProcessInfo.processInfo.systemUptime))
    }
}

@_cdecl("fs_capture_window")
@MainActor public func captureChatWindow(_ path: UnsafePointer<CChar>, _ x: Double, _ y: Double) -> Bool {
    guard let view = WindowSession.current?.root,
          let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {return false}
    view.layoutSubtreeIfNeeded()
    // Offline screenshots only. Deliver the move to this window's responder
    // chain without posting a system event or moving the user's pointer.
    if x.isFinite, y.isFinite, let window = view.window {
        let point = NSPoint(x: x, y: y)
        if let hit = view.hitTest(view.convert(point, to: view.superview)),
           let event = NSEvent.mouseEvent(with: .mouseMoved,
                   location: view.convert(point, to: nil), modifierFlags: [],
                   timestamp: ProcessInfo.processInfo.systemUptime,
                   windowNumber: window.windowNumber, context: nil,
                   eventNumber: 0, clickCount: 0, pressure: 0) {
            hit.mouseMoved(with: event)
        }
    }
    view.cacheDisplay(in: view.bounds, to: bitmap)
    guard let png = bitmap.representation(using: .png, properties: [:]) else {return false}
    do {try png.write(to: URL(fileURLWithPath: String(cString:path))); return true}
    catch {return false}
}
