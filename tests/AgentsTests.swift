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
                "draft", "labels.create", "contacts.block", "messages.send", "groups.create", "events.remote"]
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
    let panel = app.windows.first { $0.title == "Agentes y MCP" }!
    let root = panel.contentView!.subviews.first!
    func button(_ title: String) -> NSButton {
      root.subviews.compactMap { $0 as? NSButton }.first { $0.title == title }!
    }
    func chat(_ index: Int) -> NSButton {
      let table = root.subviews.compactMap { $0 as? NSScrollView }.first!.documentView as! NSTableView
      return table.view(atColumn: 0, row: index, makeIfNecessary: true) as! NSButton
    }
    precondition(chat(0).state == .off)
    precondition(button("Vista previa en el agente").state == .off)
    precondition(button("Enviar mensajes directamente").state == .off)
    button("Todos los permisos").performClick(nil)
    precondition(button("Enviar mensajes directamente").state == .on)
    chat(0).performClick(nil)
    button("Conectar").performClick(nil)
    precondition(lastEvent["op"] as? String == "connect")
    precondition(lastEvent["remote"] as? Bool == false)
    let grants = lastEvent["grants"] as! [Fixture]
    precondition(grants.count == 1 && grants[0]["account"] as? String == "one")
    precondition(grants[0]["future"] as? Bool == true)
    precondition(grants[0]["chats"] as? [String] == ["a"])
    // Remote alerts are the tunnel's own right, never part of "all" elsewhere.
    precondition(Set(grants[0]["caps"] as! [String]) == Set(caps).subtracting(["events.remote"]))
    snapshot.removeValue(forKey: "connection")
    snapshot["editor"] = ["id": "client", "name": "Demo", "remote": true, "grants": grants] as Fixture
    try present()
    precondition(chat(0).state == .on && chat(1).state == .off)
    precondition(button("Todos los permisos").state == .on)
    button("Enviar mensajes directamente").performClick(nil)
    precondition(button("Todos los permisos").state == .off)
    button("Guardar cambios").performClick(nil)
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
    precondition(rowTitle().contains("Escucha activa (1/1)"))
    button("Actualizar").performClick(nil)
    precondition(lastEvent["op"] as? String == "open")
    snapshot["clients"] = [["id":"client", "name":"Demo", "accounts":1, "monitored":1, "listening":0] as Fixture]
    try present()
    precondition(rowTitle().contains("Sin escucha"))
    snapshot["clients"] = [["id":"client", "name":"Demo", "accounts":1, "monitored":1, "listening":0, "retired":true] as Fixture]
    try present()
    precondition(rowTitle().contains("Conexión por URL retirada"))
    precondition(!root.subviews.contains { ($0 as? NSButton)?.title == "Conexión manual" })
    let tabs = root.subviews.compactMap { $0 as? NSSegmentedControl }.first!
    tabs.selectedSegment = 1
    tabs.sendAction(tabs.action, to: tabs.target)
    func text() -> String {
      root.subviews.compactMap { ($0 as? NSTextField)?.stringValue }.joined(separator: " ")
    }
    precondition(text().contains("Desactivado"))
    let key = root.subviews.compactMap { $0 as? NSSecureTextField }.first!
    let identifier = root.subviews.compactMap { $0 as? NSTextField }.first { $0.placeholderString == "tunnel_…" }!
    identifier.stringValue = "tunnel_demo"
    key.stringValue = "secret"
    button("Guardar").performClick(nil)
    precondition(lastEvent["op"] as? String == "tunnel_save" && lastEvent["key"] as? String == "secret")
    precondition(lastEvent["tunnel"] as? String == "tunnel_demo" && key.stringValue.isEmpty)
    button("Autorizar chats…").performClick(nil)
    precondition(lastEvent["op"] as? String == "tunnel_access")
    snapshot["connection"] = ["id": "tunnel", "name": "ChatGPT", "launcher": "openai:tunnel", "tunnel": true] as Fixture
    try present()
    precondition(button("Avisar a ChatGPT de mensajes nuevos").state == .off)
    precondition(root.subviews.compactMap { $0 as? NSButton }.first { $0.title.hasPrefix("Autorizo") }!.state == .off)
    snapshot.removeValue(forKey: "connection")
    snapshot["tunnel"] = ["enabled": true, "authorized": true, "announces": true, "keyed": true, "phase": "ready",
      "id": "tunnel_demo", "testing": true, "pending": 2, "last": 1_797_973_000, "error": "timeout", "dropped": 1,
      "subscriptions": [["id": "sub_1", "chat": "Demo", "expires": 1_798_000_000, "pending": 2] as Fixture]] as Fixture
    try present()
    precondition(text().contains("Conectado con OpenAI") && text().contains("En cola: 2"))
    precondition(text().contains("no respondió a tiempo") && rowTitle().contains("Mensajes de Demo"))
    list.selectRowIndexes([0], byExtendingSelection: false)
    button("Cancelar suscripción").performClick(nil)
    precondition(lastEvent["op"] as? String == "unsubscribe" && lastEvent["id"] as? String == "sub_1")
    button("Enviar prueba").performClick(nil)
    precondition(lastEvent["op"] as? String == "tunnel_ping")
    tabs.selectedSegment = 3
    tabs.sendAction(tabs.action, to: tabs.target)
    let guide = root.subviews.compactMap { ($0 as? NSTextField)?.stringValue }.joined(separator: " ")
    precondition(guide.contains("stdio") && !guide.contains("OAuth") && !guide.contains("token"))
    _ = button("Copiar configuración")
    print("Agents panel OK")
  }
}
