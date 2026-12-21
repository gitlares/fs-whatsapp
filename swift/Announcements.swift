import AppKit

// Post synchronously so a queued task cannot speak an old account's text
// after the user switches accounts or locks the window.
@_cdecl("fs_announce")
func fsAnnounce(_ bytes: UnsafePointer<UInt8>, _ length: Int, _ urgent: Bool) {
    guard Thread.isMainThread, length > 0, NSWorkspace.shared.isVoiceOverEnabled,
          NSApp.isActive, let window = NSApp.mainWindow,
          window.isKeyWindow, window.isVisible, window.occlusionState.contains(.visible)
    else { return }
    let text = String(decoding: UnsafeBufferPointer(start: bytes, count: length), as: UTF8.self)
    let priority: NSAccessibilityPriorityLevel = urgent ? .high : .medium
    NSAccessibility.post(element: window, notification: .announcementRequested, userInfo: [
        .announcement: text, .priority: priority.rawValue
    ])
}
