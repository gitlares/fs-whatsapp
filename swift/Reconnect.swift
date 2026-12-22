import AppKit
import Network

/// Tells the tunnel when the Mac wakes up or its network changes, so that it
/// connects anew at once. The system calls; nothing here polls.
private final class Reconnect {
  static var current: Reconnect?
  private let monitor = NWPathMonitor()
  private var wake: NSObjectProtocol?
  private var last: String?

  init(_ changed: @escaping @convention(c) () -> Void) {
    wake = NSWorkspace.shared.notificationCenter.addObserver(
      forName: NSWorkspace.didWakeNotification, object: nil, queue: .main
    ) { _ in changed() }
    monitor.pathUpdateHandler = { [weak self] path in
      guard let self else { return }
      // The same route is often reported again. The first report is no change.
      let route = "\(path.status) \(path.availableInterfaces.map(\.name)) \(path.gateways)"
      defer { self.last = route }
      if self.last != nil && self.last != route && path.status == .satisfied { changed() }
    }
    monitor.start(queue: .main)
  }
  deinit {
    monitor.cancel()
    if let wake { NSWorkspace.shared.notificationCenter.removeObserver(wake) }
  }
}

@_cdecl("fs_reconnect_watch")
public func watchReconnect(_ changed: (@convention(c) () -> Void)?) {
  dispatchPrecondition(condition: .onQueue(.main))
  Reconnect.current = changed.map(Reconnect.init)
}
