import AppKit

public typealias FSAgentCallback = @convention(c) (UnsafePointer<CChar>) -> Void
private typealias Record = [String: Any]
private func notifyAgent(_ callback: FSAgentCallback, _ value: Record) {
  guard let data = try? JSONSerialization.data(withJSONObject: value) else { return }
  String(decoding: data, as: UTF8.self).withCString { callback($0) }
}
private func readAgent(_ data: UnsafePointer<CChar>) -> Record {
  (try? JSONSerialization.jsonObject(with: Data(String(cString: data).utf8))) as? Record ?? [:]
}

@_cdecl("fs_agents_panel")
@MainActor public func presentAgents(_ data: UnsafePointer<CChar>, _ callback: FSAgentCallback) {
  let view = Agents.shared ?? Agents(callback)
  Agents.shared = view
  view.update(readAgent(data))
}
@_cdecl("fs_agents_close")
@MainActor public func closeAgents() {
  Agents.shared?.panel.attachedSheet?.close()
  Agents.shared?.panel.close()
  Agents.shared = nil
}

private final class AgentSurface: NSView {
  override var isFlipped: Bool { true }
}
@MainActor
private final class Agents: NSObject, NSWindowDelegate, NSTableViewDataSource, NSTableViewDelegate,
  NSSearchFieldDelegate
{
  static var shared: Agents?
  let panel = NSPanel(
    contentRect: NSRect(x: 0, y: 0, width: 720, height: 664),
    styleMask: [.titled, .closable], backing: .buffered, defer: false)
  let callback: FSAgentCallback
  let root = AgentSurface()
  let table = NSTableView()
  let search = NSSearchField()
  let chooser = NSPopUpButton()
  let tabs = NSSegmentedControl(
    labels: ["ChatGPT", "Agents on This Mac", "Requests"], trackingMode: .selectOne, target: nil,
    action: nil)
  /// What each tab shows. The grants form, 1, has no tab of its own.
  static let pages = [4, 0, 2]
  var formOpen = false
  var page: Int {
    get { formOpen ? 1 : Self.pages[max(tabs.selectedSegment, 0)] }
    set {
      formOpen = newValue == 1
      tabs.selectedSegment = Self.pages.firstIndex(of: newValue) ?? 0
    }
  }
  /// The key and tunnel fields, once both are saved.
  var changingKey = false
  /// One checkbox per permission instead of one per task.
  var detailed = false
  var exceptionsOnly = false
  let toggle = NSSwitch()
  let grantAccount = NSButton(checkboxWithTitle: "Use this account", target: nil, action: nil)
  let scope = NSPopUpButton()
  let allRights = NSButton(checkboxWithTitle: "Everything", target: nil, action: nil)
  var editor: Record? { data["editor"] as? Record }
  var editingID: String? { editor?["id"] as? String }
  var numbers: [String: Set<String>] = [:]
  var removed: [String: Set<String>] = [:]
  var originalExclusions: [String: Set<String>] = [:]
  var previousNumbers: [String: [Record]] = [:]
  var reviewing: String?
  var connection: Record? { data["connection"] as? Record }
  var requestID: String? { connection?["id"] as? String }
  var fixed = Set<String>()
  var authorized = Set<String>()
  var initialized = false
  var available: Set<String> {
    let chats = accounts.first { $0["id"] as? String == accountID }?["chats"] as? [Record] ?? []
    return Set(chats.compactMap { $0["id"] as? String })
  }
  // Dynamic scopes store exceptions, fixed scopes store inclusions.
  func included(_ id: String) -> Bool {
    (choices[accountID]?.contains(id) == true) == fixed.contains(accountID)
  }
  func resetGrants() {
    exceptionsOnly = false
    fixed.removeAll()
    authorized.removeAll()
    choices.removeAll()
    rights.removeAll()
    selectedNames.removeAll()
    replacements.removeAll()
    numbers.removeAll()
    removed.removeAll()
    originalExclusions.removeAll()
    previousNumbers.removeAll()
    initialized = false
    search.stringValue = ""
    remote.state = .off
  }
  let remote = NSButton(checkboxWithTitle: "", target: nil, action: nil)
  var data: Record = [:]
  var accounts: [Record] { data["accounts"] as? [Record] ?? [] }
  // ChatGPT has a tab of its own.
  var clients: [Record] {
    (data["clients"] as? [Record] ?? []).filter { $0["tunnel"] as? Bool != true }
  }
  var pending: [Record] { data["pending"] as? [Record] ?? [] }
  var rows: [Record] = []
  var choices: [String: Set<String>] = [:]
  var rights: [String: Set<String>] = [:]
  var selectedNames: [String: [String]] = [:]
  var replacements: [String: [String]] = [:]
  // Only ChatGPT can supply download links.
  var caps: [String] {
    let all = data["capabilities"] as? [String] ?? []
    return forTunnel ? all.filter { !["images.send", "files.send", "uploads.send"].contains($0) } : all.filter { !["events.remote", "media.send"].contains($0) }
  }
  var accountID: String { (chooser.selectedItem?.representedObject as? String) ?? "" }
  var selected: Record? { rows.indices.contains(table.selectedRow) ? rows[table.selectedRow] : nil }
  let tunnelToggle = NSSwitch()
  let tunnelID = NSTextField()
  let tunnelKey = NSSecureTextField()
  var tunnel: Record { data["tunnel"] as? Record ?? [:] }
  var forTunnel: Bool { (connection ?? editor)?["tunnel"] as? Bool == true }
  let counter = NSTextField(labelWithString: "")
  var running: Bool { data["running"] as? Bool == true }
  // The client starts this same copy of the app.
  var command: String { Bundle.main.executablePath ?? "/Applications/FS Whats.app/Contents/MacOS/fs-whats" }
  var demo: Bool { data["demo"] as? Bool == true }
  static let names = [
    "discover": "See the list of chats", "contacts.read": "See names and phone numbers",
    "read": "Read messages", "search": "Search messages", "monitor": "Watch for new messages",
    "attachments": "Open photos and files", "transcribe": "Transcribe voice messages",
    "notes.read": "Read notes", "notes.write": "Write notes", "labels.read": "See labels",
    "labels.write": "Assign labels", "draft": "Preview a message", "labels.create": "Create labels",
    "contacts.block": "Ask to block contacts", "messages.send": "Send messages",
    "groups.create": "Create groups", "photos.read": "See profile photos",
    "images.send": "Send images up to 2 MiB", "files.send": "Send files selected in FS Whats",
    "uploads.send": "Send files from this agent",
    "media.send": "Send photos, videos and files", "events.remote": "Alert ChatGPT to new messages",
  ]
  /// What an owner decides on. Each permission stays separate underneath.
  static let tasks: [(String, [String])] = [
    ("Read and search messages", ["discover", "read", "search", "monitor"]),
    ("Alert ChatGPT to new messages", ["events.remote"]),
    ("See photos, files and voice messages", ["photos.read", "attachments", "transcribe"]),
    ("See names and phone numbers", ["contacts.read"]),
    ("Use labels and notes", ["labels.read", "labels.write", "labels.create", "notes.read", "notes.write"]),
    ("Send messages", ["messages.send", "draft"]),
    ("Send files from this agent", ["uploads.send"]),
    ("Send images up to 2 MiB", ["images.send"]),
    ("Send files selected in FS Whats", ["files.send"]),
    ("Send photos, videos and files", ["media.send"]),
    ("Create groups", ["groups.create"]),
    ("Ask to block contacts", ["contacts.block"]),
  ]
  /// The checkboxes of the form: a title and the permissions each one holds.
  var choicesShown: [(String, [String])] {
    if detailed { return caps.map { (Self.names[$0] ?? $0, [$0]) } }
    return Self.tasks.compactMap { title, held in
      let offered = held.filter(caps.contains)
      return offered.isEmpty ? nil : (title, offered)
    }
  }
  init(_ callback: @escaping FSAgentCallback) {
    self.callback = callback
    super.init()
    panel.title = "Agents & MCP"
    panel.isReleasedWhenClosed = false
    panel.delegate = self
    panel.hidesOnDeactivate = false
    panel.center()
    root.frame = panel.contentView!.bounds
    root.autoresizingMask = [.width, .height]
    panel.contentView?.addSubview(root)
    page = 0
    tabs.target = self
    tabs.action = #selector(redraw)
    toggle.target = self
    toggle.action = #selector(enable)
    tunnelToggle.target = self
    tunnelToggle.action = #selector(switchTunnel)
    tunnelToggle.setAccessibilityLabel("Connect to ChatGPT")
    toggle.setAccessibilityLabel("Agent access")
    tunnelID.placeholderString = "tunnel_…"
    tunnelID.setAccessibilityLabel("Tunnel ID")
    tunnelKey.setAccessibilityLabel("API key")
    allRights.target = self
    allRights.action = #selector(toggleRights)
    search.placeholderString = "Name or phone number"
    search.delegate = self
    chooser.target = self
    chooser.action = #selector(changeAccount)
    grantAccount.target = self
    grantAccount.action = #selector(authorizeAccount)
    scope.addItems(withTitles: ["All chats, except the checked ones", "Only the checked chats"])
    scope.target = self
    scope.action = #selector(changeScope)
    remote.target = self
    remote.action = #selector(consent)
    NotificationCenter.default.addObserver(
      self, selector: #selector(stayAbove(_:)), name: NSWindow.didBecomeKeyNotification, object: nil)
    table.addTableColumn(NSTableColumn(identifier: .init("item")))
    table.headerView = nil
    table.rowHeight = 30
    table.dataSource = self
    table.delegate = self
    table.style = .inset
    table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
    table.doubleAction = #selector(openRow)
    table.target = self
  }
  /// The chats window never covers this one. Other apps do, as usual.
  @objc func stayAbove(_ notification: Notification) {
    guard let window = notification.object as? NSWindow, window !== panel, !window.isSheet,
      window.level == .normal, !(window is NSPanel), window.isVisible else { return }
    DispatchQueue.main.async { [weak self, weak window] in
      guard let self, let window, self.panel.isVisible, !self.panel.isMiniaturized else { return }
      self.panel.order(.above, relativeTo: window.windowNumber)
    }
  }
  @objc func consent() { counter.textColor = .secondaryLabelColor }
  func windowWillClose(_ notification: Notification) {
    Agents.shared = nil
    notifyAgent(callback, ["op": "close", "id": requestID ?? ""])
  }
  func update(_ snapshot: Record) {
    let previous = accountID
    let wasPending = pending.count
    let lastRequest = requestID
    let lastEdit = editingID
    let wasTunnel = forTunnel
    data = snapshot
    if let reviewing, !pending.contains(where: { $0["id"] as? String == reviewing }),
      let sheet = panel.attachedSheet {
      panel.endSheet(sheet, returnCode: .cancel)
    }
    var preferred = previous
    if requestID != lastRequest || editingID != lastEdit {
      let returning = wasTunnel ? 4 : 0
      resetGrants()
      page = requestID == nil && editingID == nil ? returning : 1
      if forTunnel { remote.state = .off }
      if let editor, let grants = editor["grants"] as? [Record] {
        initialized = true
        remote.state = editor["remote"] as? Bool == true ? .on : .off
        preferred = grants.first?["account"] as? String ?? ""
        for grant in grants {
          guard let id = grant["account"] as? String else { continue }
          authorized.insert(id)
          if grant["future"] as? Bool != true { fixed.insert(id) }
          choices[id] = Set(grant["chats"] as? [String] ?? [])
          selectedNames[id] = grant["selectedFiles"] as? [String] ?? []
          rights[id] = Set(grant["caps"] as? [String] ?? [])
          if !fixed.contains(id) { originalExclusions[id] = choices[id] }
          previousNumbers[id] = grant["numbers"] as? [Record] ?? []
        }
      }
    }
    toggle.isEnabled = requestID == nil && editingID == nil
    if !formOpen && !panel.isVisible && wasPending == 0 {
      if !pending.isEmpty { page = 2 }
      else if !clients.isEmpty && !configured { page = 0 }
    }
    // Requests only take a tab while there are any.
    let current = page
    tabs.segmentCount = pending.isEmpty ? 2 : 3
    if !pending.isEmpty { tabs.setLabel("Requests (\(pending.count))", forSegment: 2) }
    if current == 2 && pending.isEmpty { page = 0 }
    chooser.removeAllItems()
    for (i, account) in accounts.enumerated() {
      let title = account["name"] as? String ?? "Account"
      let number = account["phone"] as? String ?? ""
      chooser.addItem(withTitle: "\(i+1). \(title)   \(number)")
      chooser.lastItem?.representedObject = account["id"]
      if account["id"] as? String == preferred { chooser.selectItem(at: i) }
    }
    // A status that arrives while the owner types must not take the field away.
    let typing = page == 4 && panel.firstResponder is NSTextView && lastRequest == requestID
    if !typing { redraw() }
    if !panel.isVisible || data["front"] as? Bool == true {
      NSApp.activate()
      panel.deminiaturize(nil)
      panel.makeKeyAndOrderFront(nil)
    }
    if requestID != nil && lastRequest != requestID {
      bringForward()
    }
    showNextConfirmation()
  }
  func bringForward() {
    NSApp.activate()
    panel.orderFrontRegardless()
    panel.makeKeyAndOrderFront(nil)
    NSApp.requestUserAttention(.informationalRequest)
  }
  func place(_ view: NSView, _ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat = 26) {
    view.frame = NSRect(x: x, y: y, width: w, height: h)
    root.addSubview(view)
  }
  func label(_ text: String, _ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ bold: Bool = false) {
    let l = NSTextField(labelWithString: text)
    l.lineBreakMode = .byTruncatingTail
    l.textColor = bold ? .labelColor : .secondaryLabelColor
    l.font = bold ? .boldSystemFont(ofSize: 14) : .systemFont(ofSize: 12)
    place(l, x, y, width, 20)
  }
  func button(_ title: String, _ action: Selector, _ x: CGFloat, _ y: CGFloat, _ width: CGFloat) {
    place(NSButton(title: title, target: self, action: action), x, y, width, 30)
  }
  func wrapped(_ text: String, _ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat) {
    let l = NSTextField(wrappingLabelWithString: text)
    l.font = .systemFont(ofSize: 13)
    l.textColor = .secondaryLabelColor
    l.isSelectable = false
    place(l, x, y, width, height)
  }
  @objc func redraw() {
    table.removeFromSuperview()
    root.subviews.forEach { $0.removeFromSuperview() }
    toggle.state = running ? .on : .off
    let scroll = NSScrollView()
    scroll.hasVerticalScroller = true
    scroll.autohidesScrollers = true
    scroll.borderType = .bezelBorder
    scroll.documentView = table
    if page != 1 {
      place(toggle, 22, 17, 42)
      label(demo ? "Agent access (demo)" : "Agent access", 74, 22, 170, true)
      label(running ? "On" : "Off. Nothing can connect.", 246, 23, 450)
      place(tabs, 110, 58, 500, 30)
    }
    switch page {
    case 4: tunnelPage(scroll)
    case 1: permissionsForm(scroll)
    case 2:
      label("Agents asked for these. Nothing happens until you approve. They expire in 10 minutes.", 22, 111, 680)
      place(scroll, 22, 146, 676, 346)
      button("Reject", #selector(reject), 440, 510, 120)
      button("Review…", #selector(review), 568, 510, 134)
    default: localPage(scroll)
    }
    label(data["error"] as? String ?? "", 22, 628, 680)
    reload()
  }
  func localPage(_ scroll: NSScrollView) {
    if clients.isEmpty {
      label("Connect an agent such as Claude Code or Codex", 22, 112, 670, true)
      wrapped("1.  Turn on Agent access above.\n2.  Click Copy Setup and paste it into your agent's MCP servers.\n3.  Start the agent and approve it here.",
        22, 140, 670, 62)
    } else {
      label("Connected agents", 22, 112, 670, true)
      place(scroll, 22, 140, 676, 220)
      button("Permissions…", #selector(edit), 18, 370, 140)
      button("Remove", #selector(revoke), 162, 370, 110)
      button("Refresh", #selector(refreshStatus), 276, 370, 110)
    }
    let y: CGFloat = clients.isEmpty ? 212 : 370
    if running { button("Copy Setup", #selector(copyConfiguration), clients.isEmpty ? 18 : 562, y, 140) }
    if clients.contains(where: { $0["retired"] as? Bool == true }) {
      label("Agents marked “Old connection” no longer work. Remove them and connect again.", 22, 412, 680)
    }
    label("Voice messages", 22, 468, 400, true)
    label(
      (data["model"] as? String).map { "Transcribed on this Mac with " + $0 }
        ?? "To let agents read them, choose a whisper.cpp model file (.bin).", 22, 494, 500)
    button("Choose Model…", #selector(model), 552, 488, 150)
    wrapped("An agent on this Mac may still send what it reads to an online model. Check its settings first.",
      22, 560, 680, 40)
  }
  func permissionsForm(_ scroll: NSScrollView) {
    if !initialized && !accountID.isEmpty {
      initialized = true
      if accounts.count == 1 { authorized.insert(accountID) }
    }
    if rights[accountID] == nil {
      rights[accountID] = ["discover", "read", "search", "monitor"]
    }
    let name = connection?["name"] as? String ?? editor?["name"] as? String ?? ""
    label(requestID != nil ? "Connect \(name)?" : "Permissions for \(name)", 22, 20, 670, true)
    if let launcher = connection?["launcher"] as? String {
      label(forTunnel ? "Choose what ChatGPT can see and do." : "Approve only if you just started it. Signed by \(launcher)", 22, 42, 670)
    }
    grantAccount.state = authorized.contains(accountID) ? .on : .off
    grantAccount.isEnabled = !accountID.isEmpty
    if accounts.count > 1 || (editingID != nil && !authorized.contains(accountID)) {
      place(chooser, 20, 72, 388)
      place(grantAccount, 418, 75, 276, 21)
    } else {
      label(chooser.title.isEmpty ? "Link a WhatsApp account first" : chooser.title, 22, 75, 670)
    }
    let dynamic = !fixed.contains(accountID)
    let enabled = authorized.contains(accountID)
    label("Which chats", 22, 114, 338, true)
    scope.selectItem(at: dynamic ? 0 : 1)
    scope.isEnabled = enabled
    place(scope, 19, 138, 346)
    search.isEnabled = enabled
    place(search, 22, 170, 340)
    place(scroll, 22, 202, 340, 262)
    if dynamic {
      button("Exclude a Number…", #selector(excludeNumber), 18, 470, 170)
      button(exceptionsOnly ? "Show All" : "Show Excluded", #selector(filterExceptions), 190, 470, 176)
    } else {
      button("Check All", #selector(all), 18, 470, 170)
      button("Check None", #selector(clear), 190, 470, 176)
    }
    counter.lineBreakMode = .byWordWrapping
    counter.maximumNumberOfLines = 2
    counter.font = .systemFont(ofSize: 12)
    counter.textColor = .secondaryLabelColor
    place(counter, 22, 505, 340, 34)
    label("What it can do", 390, 114, 200, true)
    allRights.state = !caps.isEmpty && Set(caps).isSubset(of: rights[accountID] ?? []) ? .on : .off
    allRights.isEnabled = enabled
    place(allRights, 598, 114, 104, 20)
    let step: CGFloat = detailed ? 17.8 : 29
    for (i, choice) in choicesShown.enumerated() {
      let b = NSButton(checkboxWithTitle: choice.0, target: self, action: #selector(right(_:)))
      b.tag = i
      b.allowsMixedState = choice.1.count > 1
      let held = choice.1.filter { rights[accountID]?.contains($0) == true }.count
      b.state = held == 0 ? .off : held == choice.1.count ? .on : .mixed
      b.isEnabled = enabled
      place(b, 390, 142 + CGFloat(i) * step, 312, detailed ? 18 : 22)
    }
    button(detailed ? "Show Fewer" : "Show Every Permission", #selector(toggleDetail), 386, 505, 190)
    if enabled && !forTunnel && rights[accountID]?.contains("files.send") == true {
      let names = selectedNames[accountID] ?? []
      let select = NSButton(title: names.isEmpty ? "Choose Files…" : "Files (\(names.count))…",
                            target: self, action: #selector(selectFiles))
      select.toolTip = names.joined(separator: "\n")
      place(select, 578, 505, 124, 30)
    }
    remote.title = forTunnel ? "I understand that OpenAI processes what ChatGPT reads here."
      : "This agent may send what it reads to an online model."
    place(remote, 22, 548, 680, 22)
    let writes = ["uploads.send", "files.send", "messages.send", "images.send", "media.send", "groups.create"]
    if authorized.contains(where: { id in writes.contains { rights[id]?.contains($0) == true } }) {
      label("It can write to people as you, without asking in FS Whats.", 22, 586, 380)
    }
    button(requestID == nil ? "Cancel" : "Don’t Connect", #selector(cancelForm), 406, 580, 140)
    button(requestID == nil ? "Save" : "Connect", #selector(add), 552, 580, 150)
  }
  func reload() {
    switch page {
    case 1:
      let chats = accounts.first { $0["id"] as? String == accountID }?["chats"] as? [Record] ?? []
      let term = search.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
      let digits = term.allSatisfy { "0123456789+ ()-.".contains($0) } ? term.filter { $0.isNumber } : ""
      let dynamic = !fixed.contains(accountID)
      var extras: [Record] = []
      if dynamic {
        for item in previousNumbers[accountID] ?? [] {
          guard let key = item["id"] as? String, let hint = item["hint"] as? String,
            removed[accountID]?.contains(key) != true else { continue }
          extras.append(["name":"Number without a chat · •••• " + hint, "exception":key])
        }
        for number in (numbers[accountID] ?? []).sorted() {
          extras.append(["name":"Number without a chat", "phone":number,"newNumber":number])
        }
      }
      rows = (extras + chats).filter { item in
        if exceptionsOnly, let id = item["id"] as? String, included(id) { return false }
        return term.isEmpty || display(item).localizedCaseInsensitiveContains(term)
          || (!digits.isEmpty && (item["phone"] as? String)?.contains(digits) == true)
      }
      let total = choices[accountID]?.count ?? 0
      let detail = dynamic
        ? (total + extras.count == 0 ? "It sees every chat, new ones too." : "It sees every chat, new ones too, except the \(total + extras.count) you excluded.")
          + " Locked chats are never included."
        : "It sees \(total) chats. New chats are not included."
      counter.stringValue = authorized.contains(accountID) ? detail : "Check “Use this account” first."
    case 2: rows = pending
    case 4: rows = tunnel["subscriptions"] as? [Record] ?? []
    default: rows = clients
    }
    table.reloadData()
    table.sizeLastColumnToFit()
  }
  func controlTextDidChange(_ obj: Notification) { reload() }
  func display(_ row: Record) -> String {
    let title = row["name"] as? String ?? ""
    switch page {
    case 1: return title + ((row["phone"] as? String).map { "  +\($0)" } ?? "")
    case 2:
      let what = actionTitle(row)
      return
        "\(what)   ·   \(row["agent"] as? String ?? "")    →    \(row["target"] as? String ?? "")"
    case 4:
      let what: String
      if row["test"] as? Bool == true { what = "Connection test" }
      else if let chat = row["chat"] as? String { what = "New messages from " + chat }
      else {
        let kinds = ["direct": "private chats", "group": "groups", "channel": "channels"]
        what = "New messages from " + (kinds[row["type"] as? String ?? ""] ?? "all allowed chats")
      }
      let mentions = row["mentions"] as? Bool == true ? " (mentions only)" : ""
      let account = (row["account"] as? String).map { "   ·   " + $0 } ?? ""
      let waiting = row["pending"] as? Int ?? 0
      return what + mentions + account + (waiting > 0 ? "   ·   \(waiting) waiting" : "")
    default:
      let monitored = row["monitored"] as? Int ?? 0
      let listening = row["listening"] as? Int ?? 0
      let status: String
      if row["retired"] as? Bool == true { status = "Old connection" }
      else if monitored == 0 { status = "Connected" }
      else if listening > 0 { status = "Listening for messages" }
      else if let seconds = row["lastPoll"] as? Int {
        status = seconds < 60 ? "Checked \(seconds) s ago" : "Checked \(seconds / 60) min ago"
      } else { status = "Not listening" }
      return "\(title)   ·   \(status)"
    }
  }
  func numberOfRows(in tableView: NSTableView) -> Int { rows.count }
  func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView?
  {
    let item = rows[row]
    let title = display(item)
    if page == 1 {
      let box = NSButton(checkboxWithTitle: title, target: self, action: #selector(choose(_:)))
      box.tag = row
      box.isEnabled = authorized.contains(accountID)
      box.state = (item["id"] as? String).map { choices[accountID]?.contains($0) == true } ?? true ? .on : .off
      box.toolTip = title
      return box
    }
    let l = NSTextField(labelWithString: title)
    l.lineBreakMode = .byTruncatingTail
    return l
  }
  @objc func choose(_ sender: NSButton) {
    guard authorized.contains(accountID), rows.indices.contains(sender.tag) else { return }
    let row = rows[sender.tag]
    if let id = row["id"] as? String {
      if sender.state == .on { choices[accountID, default: []].insert(id) }
      else { choices[accountID]?.remove(id) }
    } else if let key = row["exception"] as? String {
      removed[accountID, default: []].insert(key)
    } else if let number = row["newNumber"] as? String {
      numbers[accountID]?.remove(number)
    }
    reload()
  }
  @objc func changeAccount() {
    exceptionsOnly = false
    search.stringValue = ""
    redraw()
  }
  @objc func authorizeAccount() {
    if grantAccount.state == .on { authorized.insert(accountID) }
    else { authorized.remove(accountID) }
    redraw()
  }
  @objc func changeScope() {
    guard (scope.indexOfSelectedItem == 1) != fixed.contains(accountID) else { return }
    choices[accountID] = available.subtracting(choices[accountID] ?? [])
    if scope.indexOfSelectedItem == 0 { fixed.remove(accountID) }
    else { fixed.insert(accountID) }
    changeAccount()
  }
  @objc func all() {
    guard authorized.contains(accountID) else { return }
    choices[accountID, default: []].formUnion(rows.compactMap { $0["id"] as? String })
    reload()
  }
  @objc func clear() {
    choices[accountID] = []
    reload()
  }
  @objc func filterExceptions() {
    exceptionsOnly.toggle()
    search.stringValue = ""
    redraw()
  }
  @objc func excludeNumber() {
    guard authorized.contains(accountID) else { return }
    let alert = NSAlert()
    alert.messageText = "Exclude a phone number"
    alert.informativeText = "Include the country code. It also applies if you have no chat with that number yet."
    let input = NSTextField(frame: NSRect(x: 0, y: 0, width: 276, height: 24))
    input.stringValue = search.stringValue
    input.placeholderString = "+1 …"
    alert.accessoryView = input
    alert.window.initialFirstResponder = input
    alert.addButton(withTitle: "Exclude")
    alert.addButton(withTitle: "Cancel")
    let account = accountID, request = requestID, edit = editingID
    alert.beginSheetModal(for: panel) { [weak self] response in
      guard let self, response == .alertFirstButtonReturn, self.accountID == account,
        self.requestID == request, self.editingID == edit, self.formOpen else { return }
      let raw = input.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
      let digits = raw.filter { $0.isNumber }
      guard (7...15).contains(digits.count), digits.first != "0",
        raw.allSatisfy({ "0123456789+ ()-.".contains($0) }) else {
        self.counter.stringValue = "Enter the full number with its country code."
        return
      }
      let chats = self.accounts.first { $0["id"] as? String == account }?["chats"] as? [Record] ?? []
      if let id = chats.first(where: { $0["phone"] as? String == digits })?["id"] as? String {
        self.choices[account, default: []].insert(id)
      } else {
        self.numbers[account, default: []].insert(digits)
      }
      self.exceptionsOnly = true
      self.search.stringValue = ""
      self.redraw()
    }
  }
  @objc func selectFiles() {
    let id = accountID, request = requestID, edit = editingID
    let picker = NSOpenPanel()
    picker.allowsMultipleSelection = true
    picker.canChooseDirectories = false
    picker.message = "Choose up to 32 files, each up to 2 GB. Files over 64 MiB go as documents. This replaces the previous selection for this account."
    picker.beginSheetModal(for: panel) { [weak self] result in
      guard let self, result == .OK, self.requestID == request, self.editingID == edit,
            self.accountID == id else { return }
      guard picker.urls.count <= 32 else { self.warn("Choose up to 32 files at once."); return }
      for url in picker.urls {
        guard let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size > 0, size <= 2_000_000_000 else {
          self.warn("Choose readable, nonempty files up to 2 GB each.")
          return
        }
      }
      self.replacements[id] = picker.urls.map(\.path)
      self.selectedNames[id] = picker.urls.map(\.lastPathComponent)
      self.redraw()
    }
  }
  @objc func toggleRights() {
    rights[accountID] = allRights.state == .on ? Set(caps) : []
    redraw()
  }
  @objc func right(_ sender: NSButton) {
    let held = choicesShown[sender.tag].1
    // A partly checked task fills up first. Only a full one empties.
    if Set(held).isSubset(of: rights[accountID] ?? []) {
      rights[accountID]?.subtract(held)
    } else {
      rights[accountID, default: []].formUnion(held)
    }
    redraw()
  }
  @objc func toggleDetail() {
    detailed.toggle()
    redraw()
  }
  @objc func refreshStatus() {
    notifyAgent(callback, ["op": "refresh"])
  }
  @objc func edit() {
    guard let id = (selected ?? (clients.count == 1 ? clients.first : nil))?["id"] as? String else { NSSound.beep(); return }
    notifyAgent(callback, ["op":"edit","id":id])
  }
  @objc func enable() { notifyAgent(callback, ["op": "enable", "value": toggle.state == .on]) }
  @objc func cancelForm() {
    if let id = requestID { notifyAgent(callback, ["op":"deny", "id":id]) }
    else if let id = editingID { notifyAgent(callback, ["op":"cancel_edit","id":id]) }
  }
  @objc func add() {
    let grants: [Record] = authorized.map { id in
      var grant: Record = ["account": id, "future": !fixed.contains(id), "chats": Array(choices[id] ?? []),
       "restored":Array((originalExclusions[id] ?? []).subtracting(choices[id] ?? [])),
       "numbers":Array(numbers[id] ?? []), "removed":Array(removed[id] ?? []),
       "caps": Array(rights[id] ?? [])]
      if rights[id]?.contains("files.send") == true, let paths = replacements[id] { grant["files"] = paths }
      return grant
    }
    guard !authorized.isEmpty, authorized.allSatisfy({ id in
      rights[id]?.isEmpty == false && (!fixed.contains(id) || choices[id]?.isEmpty == false)
    }) else {
      warn("Choose at least one permission, and a chat if you picked “Only the checked chats”.")
      return
    }
    if forTunnel && remote.state != .on {
      warn("Check the box about OpenAI below to continue.")
      return
    }
    guard let id = requestID ?? editingID else { return }
    let turnOn = requestID != nil && forTunnel
    notifyAgent(callback, ["op": requestID != nil ? "connect" : "save", "id": id,
      "grants":grants, "remote": remote.state == .on])
    // Choosing Connect is what turns ChatGPT on.
    if turnOn { connectTunnel(true) }
  }
  func warn(_ text: String) {
    counter.stringValue = text
    counter.textColor = .systemRed
    NSSound.beep()
  }
  @objc func revoke() {
    guard let id = (selected ?? (clients.count == 1 ? clients.first : nil))?["id"] as? String else {
      NSSound.beep()
      return
    }
    notifyAgent(callback, ["op": "revoke", "id": id])
  }
  func day(_ value: Any?) -> String {
    guard let seconds = value as? Double else { return "" }
    return Date(timeIntervalSince1970: seconds)
      .formatted(date: .abbreviated, time: .shortened)
  }
  var configured: Bool {
    tunnel["keyed"] as? Bool == true && tunnel["authorized"] as? Bool == true
  }
  var tunnelState: String {
    switch tunnel["phase"] as? String {
    case "ready": return "Connected"
    case "starting": return "Connecting…"
    case "waiting":
      return tunnel["detail"] as? String == "offline"
        ? "No internet. It reconnects by itself." : "OpenAI is not responding. It retries by itself."
    case "refused":
      switch tunnel["detail"] as? String {
      case "http_401": return "OpenAI does not accept the API key. Change it."
      case "tunnel_runtime_key_scope_required", "tunnel_use_forbidden":
        return "The API key needs the Tunnels Use permission."
      case let detail: return "OpenAI refused the tunnel or the key (\(detail ?? ""))"
      }
    case "failed": return "Could not start. Check Keychain Access."
    case "proxy": return "Not available with a proxy"
    default: return "Off"
    }
  }
  func deliveryError(_ code: String) -> String {
    let words = [
      "timeout": "ChatGPT did not answer in time", "connection_refused": "could not connect",
      "tls_error": "the secure connection failed", "queue_full": "too many alerts were waiting",
      "address_not_public": "the destination is not allowed",
      "redirect_refused": "a redirect was refused",
    ]
    return words[code] ?? code
  }
  func tunnelPage(_ scroll: NSScrollView) {
    if configured && !changingKey { tunnelStatus(scroll) } else { tunnelSetup() }
  }
  func tunnelSetup() {
    let keyed = tunnel["keyed"] as? Bool == true
    label(configured ? "Change the tunnel or key" : "Connect ChatGPT in three steps", 22, 112, 670, true)
    label("1.  Create a tunnel, and an API key allowed to read and use tunnels.", 22, 148, 480)
    button("Open OpenAI Platform…", #selector(openPlatform), 510, 143, 192)
    label("2.  Paste both here. The key is kept in your Keychain.", 22, 190, 670)
    label("Tunnel ID", 46, 224, 90)
    if tunnelID.stringValue.isEmpty { tunnelID.stringValue = tunnel["id"] as? String ?? "" }
    place(tunnelID, 138, 220, 564, 24)
    label("API key", 46, 256, 90)
    tunnelKey.placeholderString = keyed ? "Saved" : ""
    place(tunnelKey, 138, 252, 564, 24)
    if configured { button("Cancel", #selector(cancelKey), 476, 284, 110) }
    button("Save", #selector(saveTunnel), 592, 284, 110)
    if !configured {
      label("3.  Choose what ChatGPT can see and do.", 22, 336, 480)
      button("Choose Chats…", #selector(tunnelAccess), 510, 331, 192)
      wrapped("Then add FS Whats in ChatGPT: Plugins, custom MCP server, Tunnel.", 22, 380, 680, 40)
    }
  }
  func tunnelStatus(_ scroll: NSScrollView) {
    tunnelToggle.state = tunnel["enabled"] as? Bool == true ? .on : .off
    place(tunnelToggle, 22, 108, 42)
    label("ChatGPT", 74, 113, 90, true)
    label(tunnelState, 166, 114, 536)
    button("Permissions…", #selector(tunnelAccess), 18, 146, 140)
    button("Change Key…", #selector(changeKey), 162, 146, 130)
    button("Disconnect…", #selector(forgetTunnel), 296, 146, 130)
    let phase = tunnel["phase"] as? String
    if tunnel["enabled"] as? Bool == true && phase != "ready" && phase != "proxy" {
      button("Try Again", #selector(checkTunnel), 582, 146, 120)
    }
    label("Alerts", 22, 206, 400, true)
    let subscriptions = tunnel["subscriptions"] as? [Record] ?? []
    if tunnel["announces"] as? Bool != true {
      wrapped("Off. To let ChatGPT react by itself when a message arrives, turn on “Alert ChatGPT to new messages” in Permissions.",
        22, 232, 680, 40)
    } else if subscriptions.isEmpty {
      wrapped("None yet. Ask ChatGPT: “Watch my WhatsApp and tell me when something important arrives.”",
        22, 232, 680, 40)
    }
    if !subscriptions.isEmpty {
      place(scroll, 22, 232, 676, 176)
      button("Stop Alert", #selector(unsubscribe), 18, 416, 120)
    }
    if tunnel["testing"] as? Bool == true { button("Send Test", #selector(pingTunnel), 142, 416, 120) }
    var facts: [String] = []
    if tunnel["last"] is Double { facts.append("Last alert: " + day(tunnel["last"])) }
    if let waiting = tunnel["pending"] as? Int, waiting > 0 { facts.append("\(waiting) waiting") }
    label(facts.joined(separator: "   ·   "), 22, 458, 680)
    var problems: [String] = []
    if let error = tunnel["error"] as? String { problems.append("Last problem: " + deliveryError(error)) }
    if let dropped = tunnel["dropped"] as? Int, dropped > 0 { problems.append("\(dropped) not delivered") }
    if tunnel["stranger"] as? Bool == true { problems.append("Someone else in your workspace was refused") }
    label(problems.joined(separator: "   ·   "), 22, 480, 680)
    wrapped("Works while FS Whats is open and unlocked, even with its window closed. Alerts carry no text or names. ChatGPT reads the message afterwards, and nothing is marked as read.",
      22, 560, 680, 40)
  }
  @objc func changeKey() {
    changingKey = true
    redraw()
  }
  @objc func cancelKey() {
    changingKey = false
    tunnelKey.stringValue = ""
    tunnelID.stringValue = ""
    redraw()
  }
  func connectTunnel(_ on: Bool) {
    if on && !running { notifyAgent(callback, ["op": "enable", "value": true]) }
    notifyAgent(callback, ["op": "tunnel", "value": on])
  }
  @objc func switchTunnel() { connectTunnel(tunnelToggle.state == .on) }
  @objc func tunnelAccess() { notifyAgent(callback, ["op": "tunnel_access"]) }
  @objc func pingTunnel() { notifyAgent(callback, ["op": "tunnel_ping"]) }
  @objc func checkTunnel() { notifyAgent(callback, ["op": "tunnel_check"]) }
  @objc func unsubscribe() {
    guard page == 4, let id = selected?["id"] as? String else { NSSound.beep(); return }
    notifyAgent(callback, ["op": "unsubscribe", "id": id])
  }
  @objc func openPlatform() {
    NSWorkspace.shared.open(URL(string: "https://platform.openai.com/settings/organization/tunnels")!)
  }
  @objc func forgetTunnel() {
    let alert = NSAlert()
    alert.messageText = "Disconnect ChatGPT?"
    alert.informativeText = "This deletes the API key, ChatGPT’s permissions and its alerts from this Mac. The tunnel and the key stay in OpenAI Platform until you delete them there."
    alert.addButton(withTitle: "Cancel")
    alert.addButton(withTitle: "Disconnect").hasDestructiveAction = true
    alert.beginSheetModal(for: panel) { [weak self] answer in
      guard let self, answer == .alertSecondButtonReturn else { return }
      self.tunnelID.stringValue = ""
      self.tunnelKey.stringValue = ""
      notifyAgent(self.callback, ["op": "tunnel_forget"])
    }
  }
  @objc func saveTunnel() {
    let event: Record = ["op": "tunnel_save", "tunnel": tunnelID.stringValue, "key": tunnelKey.stringValue]
    // The key goes to the Keychain and does not stay in the window.
    tunnelKey.stringValue = ""
    changingKey = false
    panel.makeFirstResponder(nil)
    notifyAgent(callback, event)
  }
  func configuration() -> String {
    let server: Record = ["mcpServers": ["fs-whats": ["command": command, "args": ["--mcp-stdio"]] as Record]]
    let data = try? JSONSerialization.data(
      withJSONObject: server, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
    return data.map { String(decoding: $0, as: UTF8.self) } ?? ""
  }
  @objc func copyConfiguration() {
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(configuration(), forType: .string)
  }
  @objc func model() {
    let picker = NSOpenPanel()
    picker.allowsMultipleSelection = false
    picker.beginSheetModal(for: panel) { [weak self] result in
      guard let self, result == .OK, let url = picker.url, url.pathExtension == "bin" else {
        return
      }
      notifyAgent(self.callback, ["op": "model", "path": url.path])
    }
  }
  @objc func reject() {
    guard let id = selected?["id"] as? String else { return }
    notifyAgent(callback, ["op": "reject", "id": id])
  }
  @objc func openRow() {
    if page == 0 { edit() }
    else if page == 2 { review() }
  }
  func actionTitle(_ row: Record) -> String {
    switch row["tool"] as? String {
    case "propose_block_contact": return "Block"
    case "propose_unblock_contact": return "Unblock"
    default: return ""
    }
  }
  func showNextConfirmation() {
    guard requestID == nil, !formOpen, panel.attachedSheet == nil, reviewing == nil,
      let row = pending.first else { return }
    confirm(row)
  }
  @objc func review() {
    guard page == 2, let row = selected else { return }
    confirm(row)
  }
  func confirm(_ row: Record) {
    let action = actionTitle(row)
    guard let id = row["id"] as? String, !action.isEmpty else { return }
    let alert = NSAlert()
    reviewing = id
    bringForward()
    alert.messageText = action + " this contact on WhatsApp?"
    alert.informativeText =
      "Agent: \(row["agent"] as? String ?? "")\nAccount: \(row["account"] as? String ?? "")   \(row["number"] as? String ?? "")\nChat: \(row["target"] as? String ?? "")   \(row["phone"] as? String ?? "")"
    alert.addButton(withTitle: "Cancel")
    alert.addButton(withTitle: demo ? "Simulate" : action)
    alert.beginSheetModal(for: panel) { [weak self] response in
      guard let self else { return }
      self.reviewing = nil
      guard self.pending.contains(where: { $0["id"] as? String == id }) else { return }
      notifyAgent(self.callback, ["op": response == .alertSecondButtonReturn ? "approve" : "reject", "id": id])
    }
  }
}
