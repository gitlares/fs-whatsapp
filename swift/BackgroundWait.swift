import AppKit
import CoreServices

// Only the resident host waits, on the main thread between windows. Workers
// can signal before that thread has entered the loop, including at startup.
private final class BackgroundSignal: @unchecked Sendable {
    static let shared = BackgroundSignal()
    private let lock = NSLock()
    private var pending = false
    private var quitting = false
    private var active: BackgroundRun?

    func wake(quit: Bool = false) {
        let run: BackgroundRun? = lock.withLock {
            if quit { quitting = true }
            guard !pending else { return nil }
            pending = true
            return active
        }
        run?.interrupt()
    }

    private func consumeLocked() -> Int32 {
        pending = false
        defer { quitting = false }
        return quitting ? 1 : 0
    }

    func wait(seconds: TimeInterval) -> Int32 {
        let run = BackgroundRun()
        let early: Int32? = lock.withLock {
            guard active == nil else { return 0 }
            guard !pending, seconds > 0 else { return consumeLocked() }
            active = run
            return nil
        }
        if let early { return early }
        run.wait(seconds: seconds)
        return lock.withLock {
            active = nil
            return consumeLocked()
        }
    }
}

// Dock Quit is an Apple event. Handle just that event between windows so
// the Rust host can shut down accounts before exiting. Preserve the exact
// handler and context installed by AppKit or the preceding window session.
private enum ResidentQuit {
    static let group = AEEventClass(kCoreEventClass)
    static let command = AEEventID(kAEQuitApplication)
    static let receive: AEEventHandlerUPP = { _, _, _ in
        BackgroundSignal.shared.wake(quit: true)
        return 0
    }

    static func run(_ app: NSApplication) {
        var old: AEEventHandlerUPP?
        var context: UnsafeMutableRawPointer?
        let status = AEGetEventHandler(group, command, &old, &context, false)
        let installed = (status == noErr || status == errAEHandlerNotFound)
            && AEInstallEventHandler(group, command, receive, nil, false) == noErr
        defer {
            if installed, AERemoveEventHandler(group, command, receive, false) == noErr, let old {
                AEInstallEventHandler(group, command, old, context, false)
            }
        }
        app.run()
    }
}

private final class BackgroundRun {
    // Accessed only on the main thread. A late block from an expired wait
    // must never stop the next wait or the next window's event loop.
    private enum Phase { case preparing, running, finished }
    private var phase = Phase.preparing
    private var application: NSApplication?

    // Called from any thread. Defer the stop until a menu or modal panel
    // finishes tracking, even when the action itself requested the wake.
    func interrupt() {
        let loop = CFRunLoopGetMain()
        CFRunLoopPerformBlock(loop, CFRunLoopMode.defaultMode.rawValue) { [weak self] in
            self?.stop()
        }
        CFRunLoopWakeUp(loop)
    }

    private func stop() {
        let previous = phase
        phase = .finished
        guard previous == .running else { return }
        guard let app = application else {
            CFRunLoopStop(CFRunLoopGetMain())
            return
        }
        app.stop(nil)
        // stop takes effect after an event. Neither a timer nor a run-loop
        // block is an NSEvent, so release nextEvent even on an idle Mac.
        if let event = NSEvent.otherEvent(with: .applicationDefined, location: .zero,
                                          modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                          windowNumber: 0, context: nil, subtype: 0, data1: 0, data2: 0) {
            app.postEvent(event, atStart: true)
        }
    }

    func wait(seconds: TimeInterval) {
        // A hidden launch creates NSApp when installing its status item.
        // Before that, service the main loop without constructing NSApplication.
        application = NSApp
        let duration = min(seconds, Date.distantFuture.timeIntervalSinceNow)
        let deadline = Timer(timeInterval: duration, repeats: false) { [weak self] _ in self?.stop() }
        RunLoop.main.add(deadline, forMode: .default)
        defer {
            phase = .finished
            deadline.invalidate()
        }
        guard let app = application else {
            guard phase == .preparing else { return }
            phase = .running
            CFRunLoopRunInMode(.defaultMode, duration, false)
            return
        }

        let center = NotificationCenter.default
        let workspace = NSWorkspace.shared.notificationCenter
        let menu = center.addObserver(forName: NSMenu.didSendActionNotification,
                                      object: nil, queue: nil) { [weak self] _ in self?.interrupt() }
        let logout = workspace.addObserver(forName: NSWorkspace.willPowerOffNotification,
                                           object: nil, queue: nil) { [weak self] _ in self?.interrupt() }
        defer {
            center.removeObserver(menu)
            workspace.removeObserver(logout)
        }
        // Setting up the workspace can itself service a pending block.
        guard phase == .preparing else { return }
        phase = .running
        // Leave event dispatch, exception handling and the delegate to AppKit.
        ResidentQuit.run(app)
    }
}

@_cdecl("fs_background_wait")
public func waitForBackgroundEvents(_ seconds: Double) -> Int32 {
    guard Thread.isMainThread else { return 0 }
    return autoreleasepool { BackgroundSignal.shared.wait(seconds: seconds) }
}

@_cdecl("fs_background_wake")
public func wakeBackgroundHost() {
    BackgroundSignal.shared.wake()
}
