// The native label sheet receives snapshots through UniFFI. It owns focus,
// keyboard navigation, VoiceOver and the system colour panel. Rust applies edits.

import AppKit

private let presets: [[UInt8]] = [
    [0xff, 0x3b, 0x30], [0xff, 0x95, 0x00], [0xff, 0xcc, 0x00], [0x34, 0xc7, 0x59],
    [0x00, 0x7a, 0xff], [0xaf, 0x52, 0xde], [0x8e, 0x8e, 0x93],
]

private func rgb(hex: String) -> [UInt8] {
    let digits = hex.hasPrefix("#") ? String(hex.dropFirst()) : hex
    guard digits.count == 6, let value = UInt32(digits, radix: 16) else { return [0x00, 0x7a, 0xff] }
    return [UInt8(value >> 16 & 0xff), UInt8(value >> 8 & 0xff), UInt8(value & 0xff)]
}

private func hex(_ c: [UInt8]) -> String { String(format: "%02x%02x%02x", c[0], c[1], c[2]) }

private func color(_ c: [UInt8]) -> NSColor {
    NSColor(srgbRed: CGFloat(c[0]) / 255, green: CGFloat(c[1]) / 255, blue: CGFloat(c[2]) / 255, alpha: 1)
}

private func isPreset(_ c: [UInt8]) -> Bool { presets.contains(c) }

/// One colour choice: a round swatch, or the wheel that opens the colour panel.
private final class Swatch: NSButton {
    var rgb: [UInt8] = [0, 0, 0]
    var chosen = false
    var wheel = false

    override var acceptsFirstResponder: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
    override var intrinsicContentSize: NSSize { NSSize(width: 18, height: 18) }
    override var focusRingMaskBounds: NSRect { bounds }
    override func drawFocusRingMask() { NSBezierPath(ovalIn: bounds.insetBy(dx: 1, dy: 1)).fill() }

    override func draw(_ dirty: NSRect) {
        let disc = bounds.insetBy(dx: 2, dy: 2)
        if wheel && !chosen {
            let centre = NSPoint(x: disc.midX, y: disc.midY)
            let radius = disc.width / 2
            for i in 0..<36 {
                let wedge = NSBezierPath()
                wedge.move(to: centre)
                wedge.appendArc(withCenter: centre, radius: radius,
                                startAngle: CGFloat(i * 10), endAngle: CGFloat((i + 1) * 10 + 1))
                wedge.close()
                NSColor(hue: CGFloat(i) / 36, saturation: 0.85, brightness: 1, alpha: 1).setFill()
                wedge.fill()
            }
        } else {
            color(rgb).setFill()
            NSBezierPath(ovalIn: disc).fill()
        }
        if chosen {
            let ring = NSBezierPath(ovalIn: bounds.insetBy(dx: 0.75, dy: 0.75))
            ring.lineWidth = 1.5
            NSColor.labelColor.setStroke()
            ring.stroke()
        }
    }

    override func accessibilityPerformPress() -> Bool {
        performClick(nil)
        return true
    }
}

private final class ManagerSheet: NSPanel {
    override var canBecomeKey: Bool { true }
}

private func caption(_ string: String, font: NSFont, colour: NSColor, width: CGFloat) -> NSTextField {
    let label = NSTextField(wrappingLabelWithString: string)
    label.font = font
    label.textColor = colour
    label.preferredMaxLayoutWidth = width
    label.isSelectable = false
    let fit = label.sizeThatFits(NSSize(width: width, height: .greatestFiniteMagnitude))
    label.frame = NSRect(x: 0, y: 0, width: width, height: ceil(fit.height))
    return label
}

private let swatchTagEdit = 100

final class SwiftLabelManager: NSObject, LabelManagerHost, NSTextFieldDelegate, NSWindowDelegate,
    @unchecked Sendable
{
    private var panel: NSPanel?
    private weak var parent: NSWindow?
    private var root: NSView?
    private var signature: UInt64 = 0
    private var newRGB: [UInt8] = [0x00, 0x7a, 0xff]
    private var editRGB: [UInt8] = [0x00, 0x7a, 0xff]
    // What the person has typed and chosen, kept across a redraw.
    private var draftName = ""
    private var editName = ""
    private var editing: String?
    private var labels: [LabelRow] = []
    private var texts: LabelManagerTexts?
    private var full = false
    private var limit = 0
    private var draftField: NSTextField?
    private var editField: NSTextField?
    private var createButton: NSButton?
    private var focusTarget: String?  // "new" or "edit", for after a redraw
    private var closing = false
    private var colourOpen = false
    private var panelNew = false

    private func send(_ event: LabelManagerEvent) { labelManagerEmit(event: event) }

    private func colourName(_ i: Int) -> String {
        guard let names = texts?.colours, i < names.count else { return "" }
        return names[i]
    }

    // MARK: host contract

    func present(window: UInt64, snapshot: LabelManagerSnapshot) -> Bool {
        guard let bits = UInt(exactly: window), let pointer = UnsafeRawPointer(bitPattern: bits) else {
            return false
        }
        let view = Unmanaged<NSView>.fromOpaque(pointer).takeUnretainedValue()
        guard let host = view.window else { return false }
        if panel == nil { parent = host }
        apply(snapshot)
        return panel != nil
    }

    func dismiss() {
        guard panel != nil else { return }
        closing = true
        close()
        closing = false
    }

    private func close() {
        closeColourPanel()
        if let panel {
            if let sheetParent = panel.sheetParent { sheetParent.endSheet(panel) }
            panel.orderOut(nil)
        }
        panel = nil
        root = nil
        editing = nil
        draftField = nil
        editField = nil
    }

    // A close by any other way (the window going away) reaches Rust once.
    func windowWillClose(_ note: Notification) {
        if panel != nil && !closing { send(.close) }
    }

    // MARK: snapshot

    private func apply(_ state: LabelManagerSnapshot) {
        let first = panel == nil
        texts = state.texts
        limit = Int(state.nameLimit)
        if first {
            newRGB = rgb(hex: state.newHex)
            draftName = ""
        }
        if !first && state.signature == signature { return }
        signature = state.signature
        labels = state.labels
        full = state.full
        if let editing, !labels.contains(where: { $0.id == editing }) {
            self.editing = nil
            editField = nil
        }
        if first {
            let sheet = ManagerSheet(
                contentRect: NSRect(x: 0, y: 0, width: 460, height: 300),
                styleMask: [.titled, .fullSizeContentView], backing: .buffered, defer: false)
            sheet.titleVisibility = .hidden
            sheet.titlebarAppearsTransparent = true
            sheet.isReleasedWhenClosed = false
            sheet.delegate = self
            if let appearance = parent?.contentView?.effectiveAppearance { sheet.appearance = appearance }
            sheet.setAccessibilityLabel(texts?.title)
            sheet.isOpaque = false
            sheet.backgroundColor = .clear
            panel = sheet
            focusTarget = "new"
            rebuild()
            parent?.beginSheet(sheet, completionHandler: nil)
            restoreFocus()
            #if FS_WHATS_DEMO
            if let path = ProcessInfo.processInfo.environment["FS_WHATS_SWIFT_LABELS_SHOT"] {
                // For looking at the sheet in the demo: its own views, without the glass.
                DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in self?.shoot(path) }
            }
            #endif
        } else {
            rebuild()
        }
    }

    // The sheet's backdrop: glass on macOS 26, the sheet material before it.
    private func backdrop(for content: NSView) -> NSView {
        if #available(macOS 26.0, *) {
            let glass = NSGlassEffectView(frame: .zero)
            glass.contentView = content
            glass.cornerRadius = 20
            return glass
        }
        let effect = NSVisualEffectView(frame: .zero)
        effect.material = .sheet
        effect.blendingMode = .behindWindow
        effect.state = .active
        effect.addSubview(content)
        content.autoresizingMask = [.width, .height]
        return effect
    }

    // MARK: controls

    private func swatch(_ c: [UInt8], wheel: Bool, chosen: Bool, name: String,
                        action: Selector, tag: Int) -> Swatch
    {
        let s = Swatch(frame: NSRect(x: 0, y: 0, width: 18, height: 18))
        s.title = ""
        s.isBordered = false
        s.bezelStyle = .regularSquare
        s.setButtonType(.momentaryChange)
        s.rgb = c
        s.wheel = wheel
        s.chosen = chosen
        s.tag = tag
        s.target = self
        s.action = action
        s.toolTip = name
        s.focusRingType = .default
        s.setAccessibilityLabel(name)
        s.setAccessibilityRole(wheel ? .button : .radioButton)
        if !wheel { s.setAccessibilityValue(chosen) }
        return s
    }

    private func symbol(_ name: String, tip: String, action: Selector, tag: Int) -> NSButton {
        let image = NSImage(systemSymbolName: name, accessibilityDescription: tip) ?? NSImage()
        let b = NSButton(image: image, target: self, action: action)
        b.isBordered = false
        b.imagePosition = .imageOnly
        b.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 13, weight: .regular)
        b.contentTintColor = .secondaryLabelColor
        b.toolTip = tip
        b.setAccessibilityLabel(tip)
        b.tag = tag
        b.frame = NSRect(x: 0, y: 0, width: 24, height: 22)
        return b
    }

    /// Seven preset colours and the wheel, left to right from `x`.
    private func addSwatches(_ row: NSView, x start: CGFloat, y: CGFloat, rgb c: [UInt8], edit: Bool) {
        var x = start
        let base = edit ? swatchTagEdit : 0
        for i in 0..<7 {
            let s = swatch(presets[i], wheel: false, chosen: presets[i] == c, name: colourName(i),
                           action: #selector(pick(_:)), tag: base + i)
            s.frame = NSRect(x: x, y: y, width: 18, height: 18)
            row.addSubview(s)
            x += 22
        }
        let wheel = swatch(c, wheel: true, chosen: !isPreset(c), name: texts?.custom ?? "",
                           action: #selector(other(_:)), tag: base)
        wheel.frame = NSRect(x: x, y: y, width: 18, height: 18)
        row.addSubview(wheel)
    }

    @objc private func pick(_ sender: NSButton) {
        let edit = sender.tag >= swatchTagEdit
        let c = presets[sender.tag % swatchTagEdit]
        if edit {
            editRGB = c
            commitEdit(keepOpen: true)
        } else {
            newRGB = c
            focusTarget = "new"
            rebuild()
        }
    }

    @objc private func other(_ sender: NSButton) {
        panelNew = sender.tag < swatchTagEdit
        let colours = NSColorPanel.shared
        colours.showsAlpha = false
        colours.isContinuous = true
        colours.setTarget(self)
        colours.setAction(#selector(colourChanged(_:)))
        colours.color = color(panelNew ? newRGB : editRGB)
        colourOpen = true
        NotificationCenter.default.removeObserver(self, name: NSWindow.willCloseNotification, object: colours)
        NotificationCenter.default.addObserver(
            self, selector: #selector(colourClosed(_:)), name: NSWindow.willCloseNotification, object: colours)
        colours.orderFront(nil)
    }

    @objc private func colourChanged(_ colours: NSColorPanel) {
        guard let c = colours.color.usingColorSpace(.sRGB) else { return }
        let picked = [c.redComponent, c.greenComponent, c.blueComponent].map { UInt8(($0 * 255).rounded()) }
        if panelNew { newRGB = picked } else { editRGB = picked }
        redrawWheels()  // The wheel shows the pick while the panel is open.
    }

    private func redrawWheels() {
        func visit(_ view: NSView) {
            if let s = view as? Swatch, s.wheel {
                s.rgb = s.tag < swatchTagEdit ? newRGB : editRGB
                s.chosen = !isPreset(s.rgb)
                s.needsDisplay = true
            }
            view.subviews.forEach(visit)
        }
        if let root { visit(root) }
    }

    @objc private func colourClosed(_ note: Notification) {
        if let object = note.object {
            NotificationCenter.default.removeObserver(self, name: NSWindow.willCloseNotification, object: object)
        }
        guard colourOpen else { return }
        colourOpen = false
        NSColorPanel.shared.setTarget(nil)
        NSColorPanel.shared.setAction(nil)
        if !panelNew && editing != nil { commitEdit(keepOpen: true) } else { rebuild() }
    }

    private func closeColourPanel() {
        guard colourOpen else { return }
        colourOpen = false
        let colours = NSColorPanel.shared
        NotificationCenter.default.removeObserver(self, name: NSWindow.willCloseNotification, object: colours)
        colours.setTarget(nil)
        colours.setAction(nil)
        colours.orderOut(nil)
    }

    private func trimmed(_ s: String) -> String { s.trimmingCharacters(in: .whitespacesAndNewlines) }

    @objc private func create(_ sender: Any?) {
        let name = trimmed(draftField?.stringValue ?? draftName)
        if name.isEmpty || full { return }
        send(.create(name: name, hex: hex(newRGB)))
        draftName = ""
        draftField?.stringValue = ""
        createButton?.isEnabled = false
    }

    private func commitEdit(keepOpen: Bool) {
        guard let editing else { return }
        let typed = trimmed(editField?.stringValue ?? editName)
        let original = labels.first { $0.id == editing }?.name
        guard let name = typed.isEmpty ? original : typed else { return }
        send(.update(id: editing, name: name, hex: hex(editRGB)))
        editName = name
        if !keepOpen {
            self.editing = nil
            editField = nil
        }
        focusTarget = keepOpen ? "edit" : nil
        rebuild()
    }

    @objc private func startEdit(_ sender: NSButton) {
        let l = labels[sender.tag]
        editing = l.id
        editName = l.name
        editRGB = rgb(hex: l.hex)
        focusTarget = "edit"
        rebuild()
    }

    @objc private func remove(_ sender: NSButton) {
        send(.delete(id: labels[sender.tag].id))
    }

    @objc private func closeSheet(_ sender: Any?) {
        closeColourPanel()
        send(.close)
    }

    // Escape backs out one level: the edit row first, then the sheet.
    private func cancel() {
        if editing != nil {
            editing = nil
            editField = nil
            focusTarget = "new"
            rebuild()
        } else {
            closeSheet(nil)
        }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy command: Selector) -> Bool {
        if command == #selector(NSResponder.cancelOperation(_:)) {
            cancel()
            return true
        }
        return false
    }

    // A name stops at the limit.
    func controlTextDidChange(_ note: Notification) {
        guard let field = note.object as? NSTextField else { return }
        if limit > 0 && field.stringValue.count > limit {
            field.stringValue = String(field.stringValue.prefix(limit))
        }
        if field === draftField {
            draftName = field.stringValue
            createButton?.isEnabled = !trimmed(field.stringValue).isEmpty
        } else {
            editName = field.stringValue
        }
    }

    @objc private func fieldAction(_ field: NSTextField) {
        if field === draftField { create(nil) } else { commitEdit(keepOpen: false) }
    }

    private func field(_ value: String, placeholder: String) -> NSTextField {
        let f = NSTextField(frame: NSRect(x: 0, y: 0, width: 100, height: 24))
        f.stringValue = value
        f.placeholderString = placeholder
        f.bezelStyle = .roundedBezel
        f.font = .systemFont(ofSize: 13.5)
        f.delegate = self
        f.target = self
        f.action = #selector(fieldAction(_:))
        f.setAccessibilityLabel(placeholder.isEmpty ? texts?.rename : placeholder)
        return f
    }

    // MARK: layout

    private func rebuild() {
        guard let panel, let texts else { return }
        let width: CGFloat = 460, inset: CGFloat = 22, cw = width - 2 * inset
        // Laid out from the top, then mirrored into AppKit's origin.
        var views: [NSView] = []
        var y: CGFloat = 22

        let title = NSTextField(labelWithString: texts.title)
        title.font = .systemFont(ofSize: 18, weight: .bold)
        title.frame = NSRect(x: inset, y: y, width: cw, height: 24)
        title.setAccessibilityRole(.staticText)
        views.append(title)
        y += 24 + 4

        let note = caption(texts.note, font: .systemFont(ofSize: 12.5), colour: .secondaryLabelColor, width: cw)
        note.frame = NSRect(x: inset, y: y, width: cw, height: note.frame.height)
        views.append(note)
        y += note.frame.height + 14

        draftField = nil
        createButton = nil
        if full {
            let warn = caption(texts.full, font: .systemFont(ofSize: 12.5), colour: .systemOrange, width: cw)
            warn.frame = NSRect(x: inset, y: y, width: cw, height: warn.frame.height)
            views.append(warn)
            y += warn.frame.height + 4
        } else {
            let button = NSButton(title: texts.create, target: self, action: #selector(create(_:)))
            button.bezelStyle = .rounded
            button.controlSize = .regular
            button.sizeToFit()
            let bw = button.frame.width
            let swatchesWidth: CGFloat = 7 * 22 + 18
            let fw = cw - swatchesWidth - bw - 20
            let f = field(draftName, placeholder: texts.placeholder)
            f.frame = NSRect(x: inset, y: y, width: fw, height: 24)
            views.append(f)
            draftField = f
            let swatches = NSView(frame: NSRect(x: inset + fw + 10, y: y, width: swatchesWidth, height: 24))
            addSwatches(swatches, x: 0, y: 3, rgb: newRGB, edit: false)
            views.append(swatches)
            button.frame = NSRect(x: inset + cw - bw, y: y - 1, width: bw, height: button.frame.height)
            button.isEnabled = !trimmed(draftName).isEmpty
            button.keyEquivalent = ""
            views.append(button)
            createButton = button
            y += 28
        }
        y += 10
        let rule = NSBox(frame: NSRect(x: inset, y: y, width: cw, height: 1))
        rule.boxType = .separator
        views.append(rule)
        y += 1 + 8

        editField = nil
        let n = labels.count
        var listHeight: CGFloat
        if n == 0 {
            let empty = caption(texts.empty, font: .systemFont(ofSize: 13), colour: .secondaryLabelColor, width: cw)
            empty.frame = NSRect(x: inset, y: y, width: cw, height: empty.frame.height)
            views.append(empty)
            listHeight = empty.frame.height
        } else {
            let rowH: CGFloat = 36
            listHeight = min(CGFloat(n) * rowH, 7 * rowH)
            let scroll = NSScrollView(frame: NSRect(x: inset - 6, y: y, width: cw + 12, height: listHeight))
            scroll.drawsBackground = false
            scroll.hasVerticalScroller = CGFloat(n) * rowH > listHeight
            scroll.autohidesScrollers = true
            scroll.borderType = .noBorder
            let doc = NSView(frame: NSRect(x: 0, y: 0, width: cw + 12, height: CGFloat(n) * rowH))
            for (i, l) in labels.enumerated() {
                let top = CGFloat(n) * rowH - CGFloat(i + 1) * rowH  // the document is not flipped
                let row = NSView(frame: NSRect(x: 0, y: top, width: cw + 12, height: rowH))
                if editing == l.id {
                    let f = field(editName, placeholder: "")
                    f.frame = NSRect(x: 6, y: 6, width: 170, height: 24)
                    f.setAccessibilityLabel(texts.rename)
                    row.addSubview(f)
                    editField = f
                    addSwatches(row, x: 6 + 170 + 12, y: 9, rgb: editRGB, edit: true)
                } else {
                    let dot = NSView(frame: NSRect(x: 6, y: (rowH - 12) / 2, width: 12, height: 12))
                    dot.wantsLayer = true
                    dot.layer?.cornerRadius = 6
                    dot.layer?.backgroundColor = color(rgb(hex: l.hex)).cgColor
                    row.addSubview(dot)
                    let name = NSTextField(labelWithString: l.name)
                    name.font = .systemFont(ofSize: 13.5, weight: .medium)
                    name.lineBreakMode = .byTruncatingTail
                    name.frame = NSRect(x: 28, y: (rowH - 18) / 2, width: cw - 28 - 150, height: 18)
                    row.addSubview(name)
                    let count = NSTextField(labelWithString: l.count)
                    count.font = .systemFont(ofSize: 12)
                    count.textColor = .secondaryLabelColor
                    count.alignment = .right
                    count.frame = NSRect(x: cw + 12 - 6 - 54 - 90, y: (rowH - 16) / 2, width: 90, height: 16)
                    row.addSubview(count)
                    let edit = symbol("pencil", tip: texts.rename, action: #selector(startEdit(_:)), tag: i)
                    edit.frame = NSRect(x: cw + 12 - 6 - 54, y: (rowH - 22) / 2, width: 24, height: 22)
                    row.addSubview(edit)
                    let trash = symbol("trash", tip: texts.delete, action: #selector(remove(_:)), tag: i)
                    trash.frame = NSRect(x: cw + 12 - 6 - 28, y: (rowH - 22) / 2, width: 24, height: 22)
                    row.addSubview(trash)
                    row.setAccessibilityLabel(l.name)
                }
                doc.addSubview(row)
            }
            scroll.documentView = doc
            doc.scroll(NSPoint(x: 0, y: doc.frame.height))  // The first row sits at the top.
            views.append(scroll)
        }
        y += listHeight + 16

        let done = NSButton(title: texts.close, target: self, action: #selector(closeSheet(_:)))
        done.bezelStyle = .rounded
        done.sizeToFit()
        done.frame = NSRect(x: inset + cw - done.frame.width, y: y, width: done.frame.width,
                            height: done.frame.height)
        views.append(done)
        y += done.frame.height + 18

        // Mirror into AppKit's bottom-left origin.
        let content = NSView(frame: NSRect(x: 0, y: 0, width: width, height: y))
        for v in views {
            var f = v.frame
            f.origin.y = y - f.maxY
            v.frame = f
            content.addSubview(v)
        }
        root = content
        let back = backdrop(for: content)
        back.frame = NSRect(x: 0, y: 0, width: width, height: y)
        panel.setContentSize(NSSize(width: width, height: y))
        panel.contentView = back
        content.frame = NSRect(x: 0, y: 0, width: width, height: y)
        restoreFocus()
    }

    #if FS_WHATS_DEMO
    private func shoot(_ path: String) {
        guard let view = panel?.contentView,
            let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds),
            view.bounds.width > 0
        else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }

    #endif

    private func restoreFocus() {
        let want = focusTarget
        focusTarget = nil
        var target: NSTextField?
        switch want {
        case "edit": target = editField
        case "new": target = draftField
        default: target = editField ?? draftField
        }
        if let target, let panel {
            panel.makeFirstResponder(target)
            if let editor = panel.fieldEditor(true, for: target) {
                editor.selectedRange = NSRange(location: (editor.string as NSString).length, length: 0)
            }
        }
    }
}

nonisolated(unsafe) private var manager: SwiftLabelManager?

#if FS_WHATS_DEMO
extension SwiftLabelManager {
    private func probeButton(_ view: NSView, action: Selector, tag: Int) -> NSButton? {
        if let button = view as? NSButton, button.action == action, button.tag == tag { return button }
        for child in view.subviews {
            if let button = probeButton(child, action: action, tag: tag) { return button }
        }
        return nil
    }

    fileprivate func probe(_ step: Int32) -> (Bool, String) {
        guard let panel, let root else { return (false, "no sheet") }
        switch step {
        case 1:
            guard let draftField, let createButton else { return (false, "no create button") }
            panel.makeFirstResponder(draftField)
            draftField.stringValue = "Probe label"
            controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: draftField))
            let enabled = createButton.isEnabled
            createButton.performClick(nil)
            return (true, "create enabled=\(enabled ? 1 : 0)")
        case 2:
            guard let swatch = probeButton(root, action: #selector(pick(_:)), tag: 4)
            else { return (false, "no swatch") }
            swatch.performClick(nil)
            return (true, "picked blue, new=\(hex(newRGB))")
        case 3:
            guard let button = probeButton(root, action: #selector(startEdit(_:)), tag: 0)
            else { return (false, "no edit button") }
            button.performClick(nil)
            guard let editField else { return (false, "no edit field") }
            let focused = panel.firstResponder === panel.fieldEditor(false, for: editField)
            editField.stringValue = "Renamed"
            controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: editField))
            fieldAction(editField)
            return (true, "editing field focused=\(focused ? 1 : 0)")
        case 4:
            guard let button = probeButton(root, action: #selector(remove(_:)), tag: 0)
            else { return (false, "no delete button") }
            button.performClick(nil)
            return (true, "delete pressed")
        case 5:
            cancel()
            return (true, "escape sent")
        default:
            let frame = panel.frame
            let size = String(format: "%.0fx%.0f", Double(frame.width), Double(frame.height))
            let inside = parent?.frame.contains(frame) == true ? 1 : 0
            let key = panel.isKeyWindow ? 1 : 0
            let sheet = panel.sheetParent != nil ? 1 : 0
            return (true, "sheet \(size) inside parent=\(inside) key=\(key) sheet=\(sheet) labels=\(labels.count) limit=\(limit)")
        }
    }

    // Capture the sheet's view tree as premultiplied RGBA, without compositor glass.
    fileprivate func snapshot() -> (UnsafeMutablePointer<UInt8>, Int32, Int32, Int32, Int32)? {
        guard let panel, let parent, let view = panel.contentView,
              let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return nil }
        view.cacheDisplay(in: view.bounds, to: rep)
        let width = rep.pixelsWide
        let height = rep.pixelsHigh
        guard let out = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height,
                                         bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                         colorSpaceName: .deviceRGB, bytesPerRow: width * 4, bitsPerPixel: 32),
              let context = NSGraphicsContext(bitmapImageRep: out) else { return nil }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        rep.draw(in: NSRect(x: 0, y: 0, width: CGFloat(width), height: CGFloat(height)))
        NSGraphicsContext.restoreGraphicsState()

        let bytes = width * height * 4
        guard let bitmap = out.bitmapData, let data = malloc(bytes) else { return nil }
        memcpy(data, bitmap, bytes)
        let scale = parent.backingScaleFactor
        let x = Int32(((panel.frame.minX - parent.frame.minX) * scale).rounded())
        let y = Int32(((parent.frame.maxY - panel.frame.maxY) * scale).rounded())
        return (data.assumingMemoryBound(to: UInt8.self), Int32(width), Int32(height), x, y)
    }
}

@_cdecl("fs_label_manager_probe")
public func probeLabelManager(_ step: Int32, _ out: UnsafeMutablePointer<UInt8>, _ capacity: Int) -> Bool {
    let (success, message) = manager?.probe(step) ?? (false, "no sheet")
    if capacity > 0 {
        var offset = 0
        for byte in message.utf8.prefix(capacity - 1) {
            out[offset] = byte
            offset += 1
        }
        out[offset] = 0
    }
    return success
}

@_cdecl("fs_label_manager_snapshot")
public func snapshotLabelManager(_ rgba: UnsafeMutablePointer<UnsafeMutablePointer<UInt8>?>,
                                 _ width: UnsafeMutablePointer<Int32>, _ height: UnsafeMutablePointer<Int32>,
                                 _ x: UnsafeMutablePointer<Int32>, _ y: UnsafeMutablePointer<Int32>) -> Bool {
    guard let (pixels, imageWidth, imageHeight, imageX, imageY) = manager?.snapshot() else { return false }
    rgba.pointee = pixels
    width.pointee = imageWidth
    height.pointee = imageHeight
    x.pointee = imageX
    y.pointee = imageY
    return true
}

@_cdecl("fs_label_manager_free")
public func freeLabelManagerSnapshot(_ rgba: UnsafeMutablePointer<UInt8>?) {
    free(rgba)
}
#endif

/// Install the native views once on the AppKit thread.
@_cdecl("fs_swift_install")
public func fsSwiftInstall() {
    UserDefaults.standard.register(defaults: ["NSInitialToolTipDelay": 150])
    if manager == nil { manager = SwiftLabelManager() }
    registerLabelManager(host: manager!)
    registerLabelMenu(host: SwiftLabelMenu())
    registerChatMenu(host: SwiftChatMenu())
    registerHistoryMenu(host: SwiftHistoryMenu())
    registerFilterRows(filters: SwiftFilterRow(labels: false), labels: SwiftFilterRow(labels: true))
}
