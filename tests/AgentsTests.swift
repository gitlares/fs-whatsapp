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
                "draft", "labels.create", "contacts.block", "messages.send"]
    let account: Fixture = ["id": "one", "name": "Demo", "chats": [
      ["id": "a", "name": "First", "phone": "15550101001"], ["id": "b", "name": "Second"]]]
    var snapshot: Fixture = [
      "accounts": [account], "capabilities": caps, "demo": true, "port": 49152,
      "connection": ["id": "request", "name": "Demo", "redirect": "http://127.0.0.1:49153/"]]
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
    precondition(button("Enviar sin otra confirmación").state == .off)
    button("Todos los permisos").performClick(nil)
    precondition(button("Enviar sin otra confirmación").state == .on)
    chat(0).performClick(nil)
    button("Conectar").performClick(nil)
    precondition(lastEvent["op"] as? String == "connect")
    precondition(lastEvent["remote"] as? Bool == false)
    let grants = lastEvent["grants"] as! [Fixture]
    precondition(grants.count == 1 && grants[0]["account"] as? String == "one")
    precondition(grants[0]["future"] as? Bool == true)
    precondition(grants[0]["chats"] as? [String] == ["a"])
    precondition(Set(grants[0]["caps"] as! [String]) == Set(caps))
    snapshot.removeValue(forKey: "connection")
    snapshot["editor"] = ["id": "client", "name": "Demo", "remote": true, "grants": grants] as Fixture
    try present()
    precondition(chat(0).state == .on && chat(1).state == .off)
    precondition(button("Todos los permisos").state == .on)
    button("Enviar sin otra confirmación").performClick(nil)
    precondition(button("Todos los permisos").state == .off)
    button("Guardar cambios").performClick(nil)
    precondition(lastEvent["op"] as? String == "save" && lastEvent["id"] as? String == "client")
    precondition(lastEvent["remote"] as? Bool == true)
    let saved = (lastEvent["grants"] as! [Fixture])[0]
    precondition(saved["chats"] as? [String] == ["a"])
    precondition(!(saved["caps"] as! [String]).contains("messages.send"))
    print("Agents panel OK")
  }
}
