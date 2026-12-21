import AppKit

private struct SearchSnapshot: Decodable {
    struct Row: Decodable {
        let stamp, text: String
        let range: [Int]?
        let read: Bool
    }
    struct Month: Decodable {
        struct Day: Decodable {
            let name: String
            let future, today, selected: Bool
        }
        let title, prev, next: String
        let latest: Bool
        let headings: [String]
        let lead: Int
        let days: [Day]
    }
    let revision, title, close, filter, clear, hint: String
    let day, footer: String?
    let calendar: Month?
    let loading: Bool
    let rows: [Row]
    let selection: Int?
}

private class SearchCanvas: NSView {
    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
}

private final class SearchInspector: SearchCanvas, NSTableViewDataSource, NSTableViewDelegate, NSPopoverDelegate {
    let canvas = SearchCanvas()
    let scroll = NSScrollView()
    let table = NSTableView()
    let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("message"))
    let calendar = NSPopover()
    let spinner = NSProgressIndicator()
    var bytes = Data()
    var page: SearchSnapshot?
    var scale: CGFloat = 1
    var pending: Int32 = 0
    var wake: (@convention(c) () -> Void)?
    var field = NSRect.zero
    let accent = NSColor(srgbRed: 0, green: 0.5, blue: 0.41, alpha: 1)

    func mount() {
        clipsToBounds = true
        addSubview(canvas)
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.autohidesScrollers = true
        table.headerView = nil
        table.backgroundColor = .clear
        table.intercellSpacing = .zero
        table.focusRingType = .none
        table.addTableColumn(column)
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.action = #selector(openResult)
        scroll.documentView = table
        spinner.style = .spinning
        calendar.behavior = .transient
        calendar.animates = false
        calendar.delegate = self
    }

    // The query field is mounted separately by the shared search editor.
    override func hitTest(_ point: NSPoint) -> NSView? {
        if field.contains(canvas.convert(point, from: superview)) { return nil }
        return super.hitTest(point)
    }

    func send(_ code: Int) {
        if pending == 0 {
            pending = Int32(code)
            wake?()
        }
    }

    @objc func click(_ sender: NSButton) { send(sender.tag) }
    @objc func openResult() {
        let row = table.clickedRow >= 0 ? table.clickedRow : table.selectedRow
        if row >= 0 && row < (page?.rows.count ?? 0) { send(1000 + row) }
    }

    func popoverDidClose(_ notification: Notification) {
        if page?.calendar != nil { send(5) }
    }

    func dismiss() {
        page = nil
        calendar.close()
        removeFromSuperview()
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        guard let page else { return 0 }
        return page.rows.count + (page.footer == nil ? 0 : 1)
    }

    func tableView(_ tableView: NSTableView, shouldSelectRow row: Int) -> Bool {
        row < (page?.rows.count ?? 0)
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row index: Int) -> NSView? {
        guard let page else { return nil }
        let s = scale
        let width = max(1, column.width - 32*s)
        guard index < page.rows.count else {
            let notice = NSTextField(wrappingLabelWithString: page.footer ?? "")
            notice.font = .systemFont(ofSize: 12*s)
            notice.textColor = .secondaryLabelColor
            return notice
        }
        let row = page.rows[index]
        let cell = SearchCanvas()
        let stamp = NSTextField(labelWithString: row.stamp)
        stamp.textColor = .secondaryLabelColor
        stamp.font = .systemFont(ofSize: 11.5*s)
        stamp.frame = NSRect(x: 16*s, y: 10*s, width: width, height: 17*s)
        let text = NSMutableAttributedString(string: row.text, attributes: [
            .font: NSFont.systemFont(ofSize: 13.5*s), .foregroundColor: NSColor.secondaryLabelColor
        ])
        if row.read && text.length >= 2 {
            text.addAttribute(.foregroundColor, value: NSColor.systemBlue, range: NSRange(location: 0, length: 2))
        }
        if let range = row.range, range.count == 2, range[0] + range[1] <= text.length {
            text.addAttributes([.font: NSFont.systemFont(ofSize: 13.5*s, weight: .semibold),
                                .foregroundColor: NSColor.labelColor],
                               range: NSRange(location: range[0], length: range[1]))
        }
        let line = NSTextField(labelWithAttributedString: text)
        line.lineBreakMode = .byTruncatingTail
        line.maximumNumberOfLines = 1
        line.frame = NSRect(x: 16*s, y: 30*s, width: width, height: 21*s)
        cell.addSubview(stamp)
        cell.addSubview(line)
        return cell
    }

    @discardableResult
    func button(_ parent: NSView, _ tag: Int, _ title: String, _ symbol: String?, _ rect: NSRect) -> NSButton {
        let b = NSButton(title: title, target: self, action: #selector(click(_:)))
        b.isBordered = false
        b.tag = tag
        b.frame = rect
        b.font = .systemFont(ofSize: scale*13)
        b.setAccessibilityLabel(title)
        if let symbol {
            b.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
            b.imagePosition = .imageOnly
            b.contentTintColor = .secondaryLabelColor
            b.toolTip = title
        }
        parent.addSubview(b)
        return b
    }

    func showMonth(_ month: SearchSnapshot.Month, anchor: NSButton) {
        let s = scale
        let body = SearchCanvas(frame: NSRect(x: 0, y: 0, width: 234*s, height: 262*s))
        let heading = NSTextField(labelWithString: month.title)
        heading.font = .systemFont(ofSize: 14.5*s, weight: .medium)
        heading.frame = NSRect(x: 12*s, y: 14*s, width: 150*s, height: 22*s)
        body.addSubview(heading)
        button(body, 6, month.prev, "chevron.left", NSRect(x: 162*s, y: 8*s, width: 30*s, height: 30*s))
        button(body, 7, month.next, "chevron.right", NSRect(x: 192*s, y: 8*s, width: 30*s, height: 30*s)).isEnabled = !month.latest
        for (i, name) in month.headings.enumerated() {
            let label = NSTextField(labelWithString: name)
            label.font = .systemFont(ofSize: 11*s)
            label.alignment = .center
            label.textColor = .secondaryLabelColor
            label.frame = NSRect(x: CGFloat(12+i*30)*s, y: 46*s, width: 30*s, height: 18*s)
            body.addSubview(label)
        }
        for (i, day) in month.days.enumerated() {
            let index = month.lead + i
            let rect = NSRect(x: CGFloat(13+index%7*30)*s, y: CGFloat(68+index/7*30)*s, width: 28*s, height: 28*s)
            let b = button(body, 101+i, String(i+1), nil, rect)
            b.setAccessibilityLabel(day.name)
            b.isEnabled = !day.future
            if day.selected {
                b.wantsLayer = true
                b.layer?.cornerRadius = 14*s
                b.layer?.backgroundColor = accent.cgColor
                b.contentTintColor = .white
                b.setAccessibilityValue(true)
            } else if day.today { b.contentTintColor = accent }
        }
        let controller = calendar.contentViewController ?? NSViewController()
        controller.view = body
        if calendar.contentViewController == nil { calendar.contentViewController = controller }
        calendar.contentSize = body.frame.size
        if !calendar.isShown {
            calendar.show(relativeTo: anchor.frame, of: canvas, preferredEdge: .maxY)
        }
    }

    func render(_ model: SearchSnapshot, scale s: CGFloat) {
        let previous = page
        page = model
        scale = s
        let w = canvas.bounds.width
        spinner.stopAnimation(nil)
        for child in canvas.subviews where child !== scroll { child.removeFromSuperview() }
        button(canvas, 1, model.close, "xmark", NSRect(x: 14*s, y: 14*s, width: 32*s, height: 32*s))
        let title = NSTextField(labelWithString: model.title)
        title.font = .systemFont(ofSize: 16*s, weight: .semibold)
        title.frame = NSRect(x: 58*s, y: 19*s, width: w-72*s, height: 24*s)
        canvas.addSubview(title)
        let anchor = button(canvas, 2, model.filter, "calendar", NSRect(x: 14*s, y: 63*s, width: 32*s, height: 32*s))
        field = NSRect(x: 58*s, y: 62*s, width: w-72*s, height: 34*s)
        if model.day != nil || model.calendar != nil { anchor.contentTintColor = accent }
        if let day = model.day {
            let chip = button(canvas, 4, day, nil, NSRect(x: 14*s, y: 105*s, width: 114*s, height: 28*s))
            chip.wantsLayer = true
            chip.layer?.cornerRadius = 14*s
            chip.layer?.backgroundColor = accent.withAlphaComponent(0.16).cgColor
            chip.contentTintColor = accent
            button(canvas, 3, model.clear, "xmark", NSRect(x: 132*s, y: 105*s, width: 28*s, height: 28*s))
        }
        let y = (model.day == nil ? 107 : 143)*s
        let rule = NSBox()
        rule.boxType = .separator
        rule.frame = NSRect(x: 0, y: y-1, width: w, height: 1)
        canvas.addSubview(rule)
        if scroll.superview == nil { canvas.addSubview(scroll) }
        scroll.frame = NSRect(x: 0, y: y, width: w, height: max(0,canvas.bounds.height-y))
        table.rowHeight = 60*s
        column.width = scroll.contentSize.width
        table.reloadData()
        if let row = model.selection, row < model.rows.count {
            table.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
            if previous?.selection != row { table.scrollRowToVisible(row) }
        } else {
            table.deselectAll(nil)
            if previous?.revision != model.revision { table.scroll(.zero) }
        }
        if model.loading {
            spinner.frame = NSRect(x: w/2-11*s, y: y+32*s, width: 22*s, height: 22*s)
            canvas.addSubview(spinner)
            spinner.startAnimation(nil)
        } else if !model.hint.isEmpty {
            let hint = NSTextField(wrappingLabelWithString: model.hint)
            hint.font = .systemFont(ofSize: 13.5*s)
            hint.textColor = .secondaryLabelColor
            hint.alignment = .center
            hint.frame = NSRect(x: 14*s, y: y+24*s, width: w-28*s, height: 90*s)
            canvas.addSubview(hint)
        }
        if let month = model.calendar { showMonth(month, anchor: anchor) }
        else { calendar.close() }
    }
}

@_cdecl("fs_chat_results")
func fsChatResults(_ raw: UnsafeMutableRawPointer, _ ppp: Float, _ rect: UnsafePointer<Float>,
                   _ clip: UnsafePointer<Float>, _ ptr: UnsafePointer<UInt8>, _ count: Int,
                   _ wake: @escaping @convention(c) () -> Void) -> Int32 {
    let root = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let old = root.subviews.first { $0 is SearchInspector } as? SearchInspector
    guard count > 0, let window = root.window else { old?.dismiss(); return 0 }
    let s = CGFloat(ppp)/window.backingScaleFactor
    func box(_ v: UnsafePointer<Float>) -> NSRect {
        NSRect(x: CGFloat(v[0])*s, y: CGFloat(v[1])*s, width: CGFloat(v[2])*s, height: CGFloat(v[3])*s)
    }
    let full = box(rect)
    var visible = full.intersection(box(clip))
    guard !visible.isEmpty else { old?.dismiss(); return 0 }
    let view = old ?? SearchInspector()
    if old == nil {
        view.mount()
        root.addSubview(view)
        view.wake = wake
    }
    let frame = NSRect(x: full.minX-visible.minX, y: full.minY-visible.minY, width: full.width, height: full.height)
    if !root.isFlipped { visible.origin.y = root.bounds.height-visible.maxY }
    view.frame = visible
    let resized = view.canvas.frame.size != frame.size
    view.canvas.frame = frame
    let data = Data(bytes: ptr, count: count)
    let changed = view.bytes != data
    let pending = changed ? 0 : view.pending
    view.pending = 0
    if changed || resized || view.scale != s {
        guard let model = try? JSONDecoder().decode(SearchSnapshot.self, from: data) else { view.dismiss(); return 0 }
        view.bytes = data
        view.render(model, scale: s)
    }
    return pending
}
