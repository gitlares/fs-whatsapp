import AppKit

private typealias Fixture = [String: Any]
private var lastEvent: Fixture = [:]
private func receive(_ value: UnsafePointer<CChar>) {
  lastEvent = try! JSONSerialization.jsonObject(with: Data(String(cString: value).utf8)) as! Fixture
}

@main
struct AgentsTests {
  @MainActor static func main() throws {
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    defer { closeAgents() }
    let caps = ["discover", "contacts.read", "read", "search", "monitor", "attachments",
                "transcribe", "notes.read", "notes.write", "labels.read", "labels.write",
                "draft", "labels.create", "contacts.block", "messages.send", "groups.create", "photos.read", "images.send", "uploads.send", "files.send", "media.send", "events.remote"]
    let account: Fixture = ["id": "one", "name": "Demo", "chats": [
      ["id": "a", "name": "First", "phone": "15550101001"], ["id": "b", "name": "Second"]]]
    var snapshot: Fixture = [
      "accounts": [account], "capabilities": caps, "demo": true, "running": true,
      "connection": ["id": "request", "name": "Demo", "launcher": "TEAM/demo"]]
    func present() throws {
      let data = try JSONSerialization.data(withJSONObject: snapshot)
      presentAgents(String(decoding: data, as: UTF8.self), receive)
    }
    try present()
    let panel = app.windows.first { $0.title == "Agents & MCP" }!
    let root = panel.contentView!.subviews.first!
    func button(_ title: String) -> NSButton {
      root.subviews.compactMap { $0 as? NSButton }.first { $0.title == title }!
    }
    func chat(_ index: Int) -> NSButton {
      let table = root.subviews.compactMap { $0 as? NSScrollView }.first!.documentView as! NSTableView
      return table.view(atColumn: 0, row: index, makeIfNecessary: true) as! NSButton
    }
    precondition(chat(0).state == .off)
    precondition(button("Read and search messages").state == .on)
    precondition(button("Send messages").state == .off)
    precondition(button("Send files from this agent").state == .off)
    button("Send files from this agent").performClick(nil)
    precondition(button("Send files from this agent").state == .on)
    precondition(!root.subviews.contains { ($0 as? NSButton)?.title == "Choose Files…" })
    precondition(button("Send images up to 2 MiB").state == .off)
    button("Send images up to 2 MiB").performClick(nil)
    precondition(button("Send images up to 2 MiB").state == .on && button("Send messages").state == .off)
    precondition(button("Send files selected in FS Whats").state == .off)
    button("Send files selected in FS Whats").performClick(nil)
    precondition(button("Choose Files…").isEnabled)
    // Remote alerts go through ChatGPT's own connection.
    precondition(!root.subviews.contains { ["Alert ChatGPT to new messages"].contains(($0 as? NSButton)?.title ?? "") })
    // Each permission stays separate and a partial choice shows as such.
    button("Show Every Permission").performClick(nil)
    button("See labels").performClick(nil)
    button("Show Fewer").performClick(nil)
    precondition(button("Use labels and notes").state == .mixed)
    button("Use labels and notes").performClick(nil)
    precondition(button("Use labels and notes").state == .on)
    button("Everything").performClick(nil)
    precondition(button("Send messages").state == .on)
    chat(0).performClick(nil)
    button("Connect").performClick(nil)
    precondition(lastEvent["op"] as? String == "connect")
    precondition(lastEvent["remote"] as? Bool == false)
    let grants = lastEvent["grants"] as! [Fixture]
    precondition(grants.count == 1 && grants[0]["account"] as? String == "one")
    precondition(grants[0]["future"] as? Bool == true)
    precondition(grants[0]["chats"] as? [String] == ["a"])
    // The tunnel's own rights are never part of "everything" elsewhere.
    precondition(Set(grants[0]["caps"] as! [String]) == Set(caps).subtracting(["events.remote", "media.send"]))
    snapshot.removeValue(forKey: "connection")
    snapshot["editor"] = ["id": "client", "name": "Demo", "remote": true, "grants": grants] as Fixture
    try present()
    precondition(chat(0).state == .on && chat(1).state == .off)
    precondition(button("Everything").state == .on)
    button("Send messages").performClick(nil)
    precondition(button("Everything").state == .off)
    button("Save").performClick(nil)
    precondition(lastEvent["op"] as? String == "save" && lastEvent["id"] as? String == "client")
    precondition(lastEvent["remote"] as? Bool == true)
    let saved = (lastEvent["grants"] as! [Fixture])[0]
    precondition(saved["chats"] as? [String] == ["a"])
    precondition(!(saved["caps"] as! [String]).contains("messages.send"))
    snapshot.removeValue(forKey: "editor")
    snapshot["clients"] = [["id":"client", "name":"Demo", "accounts":1, "monitored":1, "listening":1] as Fixture]
    try present()
    let list = root.subviews.compactMap { $0 as? NSScrollView }.first!.documentView as! NSTableView
    func rowTitle() -> String {
      (list.view(atColumn: 0, row: 0, makeIfNecessary: true) as! NSTextField).stringValue
    }
    precondition(rowTitle().contains("Listening for messages"))
    button("Refresh").performClick(nil)
    precondition(lastEvent["op"] as? String == "refresh")
    snapshot["clients"] = [["id":"client", "name":"Demo", "accounts":1, "monitored":1, "listening":0] as Fixture]
    try present()
    precondition(rowTitle().contains("Not listening"))
    snapshot["clients"] = [["id":"client", "name":"Demo", "accounts":1, "monitored":1, "listening":0, "retired":true] as Fixture]
    try present()
    precondition(rowTitle().contains("Old connection"))
    _ = button("Copy Setup")
    let tabs = root.subviews.compactMap { $0 as? NSSegmentedControl }.first!
    tabs.selectedSegment = 0
    tabs.sendAction(tabs.action, to: tabs.target)
    func text() -> String {
      root.subviews.compactMap { ($0 as? NSTextField)?.stringValue }.joined(separator: " ")
    }
    precondition(tabs.segmentCount == 2 && text().contains("three steps"))
    let key = root.subviews.compactMap { $0 as? NSSecureTextField }.first!
    let identifier = root.subviews.compactMap { $0 as? NSTextField }.first { $0.placeholderString == "tunnel_…" }!
    identifier.stringValue = "tunnel_demo"
    key.stringValue = "secret"
    button("Save").performClick(nil)
    precondition(lastEvent["op"] as? String == "tunnel_save" && lastEvent["key"] as? String == "secret")
    precondition(lastEvent["tunnel"] as? String == "tunnel_demo" && key.stringValue.isEmpty)
    button("Choose Chats…").performClick(nil)
    precondition(lastEvent["op"] as? String == "tunnel_access")
    snapshot["connection"] = ["id": "tunnel", "name": "ChatGPT", "launcher": "openai:tunnel", "tunnel": true] as Fixture
    try present()
    precondition(button("Alert ChatGPT to new messages").state == .off)
    precondition(button("Send photos, videos and files").state == .off)
    precondition(!root.subviews.contains { ($0 as? NSButton)?.title == "Send files from this agent" })
    precondition(!root.subviews.contains { ($0 as? NSButton)?.title == "Send images up to 2 MiB" })
    // Nothing connects before the owner accepts where the messages go.
    let consent = root.subviews.compactMap { $0 as? NSButton }.first { $0.title.hasPrefix("I understand") }!
    precondition(consent.state == .off)
    button("Connect").performClick(nil)
    precondition(lastEvent["op"] as? String == "tunnel_access")
    consent.performClick(nil)
    button("Connect").performClick(nil)
    precondition(lastEvent["op"] as? String == "tunnel" && lastEvent["value"] as? Bool == true)
    snapshot.removeValue(forKey: "connection")
    snapshot["tunnel"] = ["enabled": true, "authorized": true, "announces": true, "keyed": true, "phase": "ready",
      "id": "tunnel_demo", "testing": true, "pending": 2, "last": 1_797_973_000, "error": "timeout", "dropped": 1,
      "subscriptions": [["id": "sub_1", "chat": "Demo", "expires": 1_798_000_000, "pending": 2] as Fixture]] as Fixture
    try present()
    precondition(text().contains("Connected") && text().contains("2 waiting"))
    precondition(text().contains("did not answer in time") && rowTitle().contains("New messages from Demo"))
    // The key only comes back on request.
    precondition(identifier.superview == nil)
    button("Change Key…").performClick(nil)
    precondition(identifier.superview != nil)
    button("Cancel").performClick(nil)
    list.selectRowIndexes([0], byExtendingSelection: false)
    button("Stop Alert").performClick(nil)
    precondition(lastEvent["op"] as? String == "unsubscribe" && lastEvent["id"] as? String == "sub_1")
    button("Send Test").performClick(nil)
    precondition(lastEvent["op"] as? String == "tunnel_ping")
    // Another window of the app never ends up over the panel.
    let chats = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 700), styleMask: [.titled], backing: .buffered, defer: false)
    chats.isReleasedWhenClosed = false
    chats.orderFront(nil)
    NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: chats)
    RunLoop.main.run(until: Date().addingTimeInterval(0.2))
    let order = NSWindow.windowNumbers(options: [])!.map(\.intValue)
    precondition(order.firstIndex(of: panel.windowNumber)! < order.firstIndex(of: chats.windowNumber)!)
    chats.close()
    // Requests take a tab only while there are any.
    snapshot["pending"] = [["id": "ask", "agent": "Demo", "target": "First", "tool": "other"] as Fixture]
    try present()
    precondition(tabs.segmentCount == 3 && tabs.label(forSegment: 2) == "Requests (1)")
    print("Agents panel OK")
  }
}
